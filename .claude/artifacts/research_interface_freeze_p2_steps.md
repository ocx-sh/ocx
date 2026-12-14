# Research: interface freeze, phase 2 step briefs

Step briefs for [`plan_interface_freeze_p2.md`](./plan_interface_freeze_p2.md): one brief per
package, taken from read-only explorers that read the tree at `7508900e3` (the head of
`hex/interface-freeze-0.7` after phase 1). No explorer ran a build or a test, so every "red
today" claim and every line anchor comes from reading.

How a step uses this file: read "Orchestrator corrections" first, then the section of its
package. The corrections win over a brief wherever they differ. A line number is an anchor at
`7508900e3`; search for the named symbol when it moved. The briefs follow in pipeline order
(SX, CL, VAR, CHK, DOC). A brief that names a "Step 1", "Step 2" or "Step 3" of its package
is cut into plan steps by section 1.

## Orchestrator corrections

### 1. Pipeline map and step ids

| Pipeline | Packages in order | Step ids |
|---|---|---|
| SX | S1, X-TRIAGE | SX.1 to SX.6 (S1: 1 to 2, X-TRIAGE: 3 to 6: SX.3 reset, SX.4 proxy 407 on registry, index and forge, SX.5 Sigstore endpoint DNS, SX.6 proxy 407 on the Sigstore, OIDC and TUF clients) |
| CL | STAB-HELP, SUCC, CLI-JSON, D2, D1 | CL.1 to CL.13 (STAB-HELP: 1 to 3, SUCC: 4 to 6 (CL.5 covers both config commands), CLI-JSON: 7 to 9, D2: 10 to 11, D1: 12 to 13) |
| VAR | TEST-ISO, ENV-CLEANUP, WS2 | VAR.1 to VAR.7 (TEST-ISO: 1, ENV-CLEANUP: 2 to 3 and 7, WS2: 4 to 6; VAR.7 is the label step of R28) |
| CHK | IDX-GOLDEN, REPORT-INT | CHK.1 to CHK.4 (IDX-GOLDEN: 1 to 2, REPORT-INT: 3 to 4) |
| DOC | D4, D8 | DOC.1 to DOC.3 (D4: 1, D8: 2 to 3) |

A brief's own step n becomes the n-th id of its range, in order. X-TRIAGE step 3 of its brief is SX.5 (section 2), the Sigstore 407 rows are SX.6, and S1 step 3 moves to INT-2.

The parent plan fixes the order S1 then X-TRIAGE (both edit `crates/ocx_cli/src/exit/`) and
the order STAB-HELP, CLI-JSON, D2, D1. SUCC rides in CL because the help text of `config
upgrade` lives in `command/config.rs`, a help file only CL edits.

Dependencies a brief states that this section changes:

- ENV-CLEANUP lists TEST-ISO as a dependency. Both edit tests in `app/context.rs`, so they
  share one chain, and TEST-ISO goes first: it fixes the race, then ENV-CLEANUP deletes the
  test that sets an invalid value under the lock.
- REPORT-INT lists S1. S1 renames error slugs only and edits neither a report key nor
  `compat_gate.rs`, so CHK stays in wave 1. If the final ledger renames a pointer of the
  kept-name list, INT-2 makes the one-line edit of the list.
- D2 lists D1. The parent plan fixes D2 before D1, so the links to `stability.md` in the
  generated pages are dead until CL.12. Only the website link check sees that, at INT-2.
- D4 needs the page D1 creates (its link target), and D8 states rules for what SUCC,
  CLI-JSON and STAB-HELP land. DOC therefore waits for CL: wave 2.

### 2. Where a brief lists a step or a file this section moves, drop it

| Item | Owner | Brief that lists it | Who applies it instead |
|---|---|---|---|
| S1 step 3 (replace 8 stale `doc` rows with 21 R03 rows in `ledger.toml`) | INT-2 | S1 | INT-2 deletes the 8 `doc` tables and appends the 21 R03 tables after the compat gate prints them. `ledger.toml` is a hub file. The S1 brief's Facts list the indexes and old slugs. |
| `crates/ocx_cli/src/exit/detail_rows.txt` | INT-2 | S1, X-TRIAGE | The two plan sections (S1: "the orchestrator decides before step 1") are settled: plan section 7, amended 2026-12-12, governs; no pipeline commits a generated file. |
| `crates/ocx_schema/contract/baseline/errors.json` | nobody | X-TRIAGE | Never edited; only a rotation commit touches `baseline/`. |
| X-TRIAGE step 3 (Sigstore endpoint DNS failure to 75) | SX.5 | X-TRIAGE | Restored by owner ruling R25 (section 7). The earlier "keeps 69" ruling is void. |
| ENV-CLEANUP: label five declarations (`OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE`, `OCX_MIRRORS`, `OCX_PATCHES`, `OCX_AUTH_<REGISTRY>_TYPE`) `on_invalid = Error` | VAR.7 | ENV-CLEANUP, phase 1 plan | Owner ruling R28 (section 7): a label only, behaviour of the first three unchanged. The seam test gets a named exemption list. |
| `crates/ocx_schema/BUILD.bazel` and `crates/TEST_TARGET_MAP.toml` (targets and rows of `cli_fields.rs` and `index_wire.rs`) | INT-2 | CLI-JSON, IDX-GOLDEN | Two pipelines add a test file to one build file, so INT-2 adds both targets and both rows in one commit. The stanza to copy is `golden_schemas` at `crates/ocx_schema/BUILD.bazel:186-215`; the row rules are the header of `crates/TEST_TARGET_MAP.toml:1-30`. |
| `crates/ocx_cli/src/exit/ocx_package_manager.rs` (a registry row for the typed cause of an unreadable successor, if one is needed) | INT-2 | SUCC | SX owns the file and CL runs in parallel. CL.4 returns `infeasible` for that one edit and INT-2 item 1 makes it. |
| `.claude/artifacts/plan_interface_freeze.md` (SUCC row of section 6 P2, correction 13, section 7 glossary exception, Status) | done in the plan-fix pass, Status by INT-2 | SUCC | The dated lines already stand in the parent plan; INT-2 advances the Status. |
| `.claude/artifacts/plan_interface_freeze_p1.md` (R18 detail names `unreadable` at exit 0) | SUCC step 3 | SUCC | The closed plan gets one dated amendment line under that detail. It is not rewritten. |
| `test/tests/test_ci_export.py` (docstring "global-lenient contract") | SWEEP, phase 5 | D8 | Not edited here. |
| `.claude/rules/subsystem-interface-contract.md` line 73 and `AGENTS.md` line 25 (`deprecated.rs` lifetime) | D7, phase 4 | D8 | Not edited here. CHK.2 edits only the counterpart-table row of `subsystem-interface-contract.md`. |
| `website/src/content/docs/reference/glossary.md` | CL.13 | D1 | Stays with D1: `website/tests/glossary.test.mjs` compares the page with `glossary.json`, so the pair commits together. |
| A help link from STAB-HELP to `reference/command-line/#stability-levels` | none | STAB-HELP, D2 | No help text links the anchor. D2 adds the generated entry, and a docs-link test would be red between the two steps. |

### 3. Generated and hub files

No step commits a schema golden (`crates/ocx_schema/tests/golden/*.json`, the new `index.json`
included), the SDK golden (`crates/ocx_sdkgen/tests/golden/`), `crates/ocx_schema/contract/ledger.toml`,
`crates/ocx_cli/src/exit/detail_rows.txt`, a generated reference page (the pages under
`website/src/content/docs/reference/command-line/`, `reference/environment.md` and
`reference/exit-codes.md`), `Cargo.lock`, `test/SUITE_FLOOR`, `test/LINT_FLOOR`,
`crates/TEST_TARGET_MAP.toml`, the acceptance module list in `scripts/bazel_gate_proofs.py`
or a launcher blob. A step regenerates what its test reads (for example `cargo run -q -p
ocx_schema -- cli > crates/ocx_schema/tests/golden/cli.json`), runs the test, then runs `git
checkout -- <path>` on every tracked file of that kind before it commits. A golden that does
not exist yet (`index.json`) is deleted instead. A brief step that says "regenerate and
commit" or "paste the ledger stanzas" is read as "regenerate locally, then restore".
`contract_lint`, the compat gate, the golden tests and the lint tests that read a golden are
therefore red on the committed pipeline head until INT-2 regenerates; that is expected. A
reversed pin that sits in a file another pipeline owns is rewritten at INT-2, in that file.

The one exception is the glossary pair of D1 (section 2).

### 4. Names and directions the briefs leave open (rulings)

- **Stability rows.** Six leaves are experimental (`vendor`, `export`, `import`, `package
  vendor`, `package export`, `package import`). Three are internal: `launcher exec`,
  `launcher shim` and `shell state` (orchestrator decision of 2026-12-13, which follows the ADR
  and replaces the earlier two-leaf reading; the leaf names are `Leaf::LauncherExec`,
  `Leaf::LauncherShim` and `Leaf::ShellState` at `crates/ocx_cli/src/command/leaf.rs:54,103`).
  Only an experimental leaf gets the `(experimental)` prefix; an internal leaf is labelled in
  `cli.json` only. CLI-JSON asserts the three internal leaves.
- **X-TRIAGE.** The freeze changes three classifications: a connection that died after it was
  established is transient (75, issue 276), a proxy that refuses the tunnel with 407 is an
  authentication failure (80, issue 569 point 2) on every transport, and a Sigstore endpoint that
  does not resolve exits 75 (issue 569 point 1, R25). Both a reset and a plain hang-up are 75,
  and SX.3 rewrites the pinned "hang-up stays 69" tests at their sites. The 407 at the Sigstore,
  OIDC and TUF clients is an authentication row (R26, SX.6). The new slugs are
  `index_proxy_auth_failed` and `sigstore_proxy_auth_failed`. The tunnel error text sits in one
  helper whose test names the library version it was read from.
- **Evidence tests X-TRIAGE adds.** The brief has unit tests only. SX.3 adds a black-box case
  in `test/tests/test_exit_codes.py` that points the binary at a raw socket server that
  resets the connection after the first read and expects exit 75; SX.4 adds one in
  `test/tests/test_proxy_registry.py` that points the binary at a proxy answering `407`
  to CONNECT and expects exit 80. Each case builds its server inside the test module; no
  file under `test/src/` changes.
- **S1.** `ToolchainHomeNotAbsolute` takes the project-directory wording in its `#[error]`
  text, like its summary. The errors document stays at version 2; S1 bumps nothing.
- **SUCC.** The failing successor that decides the exit code is the first one in the root's
  list order, for `config upgrade` and `config update` alike. `config update` fails by cause too
  (R27): its successor status `unreadable` is removed, a released value that needs a ledger row
  at INT-2. The layer error is decided first and the successor after it. The background refresh
  keeps logging and throttling (`tick_chain` converts nothing into an error). The subject of
  the fix carries `!` because of the `config update` value; the `config upgrade` report is new
  in 0.7.0.
- **CLI-JSON.** A removed row publishes its replacement text without quotes (`exec`, not
  `'exec'`). `CONFIG_KEYS` holds
  the ten rows the brief proposes. An argument with no declared value name falls back to the
  upper-cased id, as the docs generator does. `cli_fields.rs` is a new dedicated test file of
  `crates/ocx_schema/tests/`: CL.7 creates it, CL.8 extends it. Its tests call
  `ocx_schema::schema_for("cli")` and read no golden.
- **STAB-HELP.** CL.1 also adds the prefix test to `crates/ocx_cli/tests/help_surface.rs`
  (`an_experimental_leaf_opens_its_help_with_the_prefix_and_no_other_leaf_does`), because
  evidence of a user-visible change lives in a dedicated test file; the brief's inline
  companion test stays too.
- **D2.** The model field `stability` is a `String` taken from `Leaf::stability().as_str()`, so
  `stability.rs` is not edited by D2.
- **D1.** The page links `reference/command-line/#stability-levels` (D2 lands first). It
  states that the 0.7.0 tombstones stay until 1.0 (orchestrator decision of 2026-12-13).
- **ENV-CLEANUP.** The invalid log filter is refused by a check in `apply_env`
  (`crates/ocx_cli/src/app/context_options.rs:183`, which runs before the static bypass at
  `crates/ocx_cli/src/app.rs:158`), so static-bypass commands (`version`, `completion`,
  `self activate`, plugin dispatch) exit 78 too. `LogSettings` installs a level-only fallback
  subscriber first, so stderr names the variable. The subject keeps `!` only if a v0.6.8 binary
  did not already exit 78: v0.6.8 returned the filter error from `build_env_filter` as a boxed
  error (`git show v0.6.8:crates/ocx_cli/src/tracing_init/log_settings.rs`, line 114 and the
  `builder.parse(directives)?` at line 141), which exits 1, and the static-bypass callers
  swallowed it (`git show v0.6.8:crates/ocx_cli/src/app.rs`, `init_bypass_logging` at line 204),
  so the `!` stays. VAR.2 re-checks this before its commit. The five labels of R28 are VAR.7. The
  seam test `seam_an_invalid_strict_value_exits_78_naming_the_key_and_never_the_value`
  (`crates/ocx_cli/src/app/seam.rs:762`) drives every `error` row with one literal; VAR.7 gives
  the two log rows their own invalid value and exempts `OCX_MIRRORS`, `OCX_PATCHES` and
  `OCX_AUTH_{REGISTRY}_TYPE` by name, because their readers refuse them
  (`crates/ocx_config/src/mirror.rs:124-127`, `crates/ocx_config/src/patch.rs:243-246`,
  `crates/ocx_oci/src/auth/error.rs:13-18`). `STAYS_DEFAULT` at
  `crates/ocx_env/src/vars/tests.rs:272-292` is replaced by a list that asserts `Error`.
- **WS2.** The acceptance case names are those of the brief. `render_marker.json` is the file
  name; an old `render_stamp.v2.json` stays on disk, inert.
- **IDX-GOLDEN.** The `index` kind is golden-only, like `cli-schema`: no served `$id`, no
  website genrule. `crates/ocx_schema/tests/index_wire.rs` is a new dedicated test file that
  calls `schema_for("index")` and needs no committed golden; the brief's inline library test
  of the same name moves there. The golden test rows in `golden_schemas.rs` and
  `schema_outputs.rs` are red until INT-2 creates `index.json`.
- **REPORT-INT.** The hand-kept list of kept-name pointers is the mechanism of the J7 guard,
  as the brief proposes.
- **D4.** The tests go in the new file `test/lint/test_machine_interface_page.py`, not into
  `test_schema_served_paths.py`.
- **D8.** The pytest `-k` expressions of its brief were guesses. The step command is `task
  claude:tests`, whole.

### 5. Order and test rules inside a pipeline

- Within a pipeline the package order is the order of the step ids in section 1.
- Every step runs only its own test command (the plan's Details line). A command with two
  filters is two invocations, or one cargo command with both filters after `--`.
- A new acceptance case needs `test/bin/ocx` rebuilt first (`task test` refreshes it). Run
  a module with `-n 0`.
- A doc-only step has a check as its test: a grep that names the old word, red before the edit
  and empty after.
- A website test runs from `website/` with the pinned node: `ocx exec -- node --test ...`.

### 6. What no step does

- No step bumps the errors document version (it is 2 since phase 1) or a report root.
- No step edits `CHANGELOG.md`, a file under `crates/ocx_schema/contract/baseline/`, or a
  `Cargo.lock`.
- No step adds a runtime opt-in for experimental commands, or an `OCX_EXPERIMENTAL`
  variable.
- Hand-written pages no brief names (`install-options.mdx`, `roll-out-config-changes.mdx`,
  `configuration.mdx`) belong to D5 and D6 (phase 3).

### 7. Rulings of 2026-12-13 (phase 2 planning)

- R24: Decided by the owner: `ocx config upgrade`, plain and `--check`, fails with the code
  of the cause (69, 75, 79, 80 or 65) and an error document when the root was read and no
  named successor could be read or verified. The status word `unreadable` leaves
  `ConfigUpgradeStatus`. A blocked successor keeps exit 82. SUCC carries it.
- R25: Decided by the owner: a Sigstore endpoint (Fulcio, Rekor, OIDC issuer) whose host does not
  resolve exits 75, like a registry host. The slug `endpoint_unresolvable` moves from 69 to 75
  (`crates/ocx_oci/src/endpoint.rs:288`). SX.5 carries it; INT-2 regenerates the registry files and
  pastes any ledger row the gate asks for.
- R26: Decided by the owner: a proxy 407 exits 80 on every transport: registry, index, forge, and
  the Sigstore, OIDC and TUF clients. The Sigstore sites are `crates/ocx_sign/src/sign/rekor.rs:193,236`,
  `crates/ocx_sign/src/sign/fulcio.rs:102`, `crates/ocx_sign/src/sign/oidc_ambient_inline.rs:124`,
  `crates/ocx_sign/src/verify/pipeline.rs:2003` and the TUF fetch at
  `crates/ocx_sign/src/verify/trust_root.rs:175`. SX.4 and SX.6 carry it. The tunnel error text
  is `proxy authorization required`, read from hyper-util 0.1.21 (`Cargo.lock`) in
  `TunnelError::ProxyAuthRequired`, and reqwest is 0.13.5.
- R27: Decided by the owner: an unreadable successor fails `ocx config update` and its `--check`
  by cause too, and `unreadable` leaves the `config update` successor object
  (`crates/ocx_cli/src/api/data/config_update.rs:94`, built by `successor_out` at
  `crates/ocx_cli/src/command/config_update.rs:455`). The accepted consequence: a broken or
  unreachable successor stops a host from updating its current line. The background refresh
  (`tick_chain`, `crates/ocx_package_manager/src/tasks/managed_config.rs:62`) is no command and
  keeps throttling. SUCC carries it.
- R28: Decided by the owner: the five variables are labelled `on_invalid = Error`; the first three
  keep their behaviour (the command that reads the variable exits 78); `OCX_PATCHES` keeps its
  recorded exception. The `on_invalid` description in `cli.json`
  (`crates/ocx_schema/src/cli.rs:175-176`) and the `OnInvalid` doc comments
  (`crates/ocx_env/src/lib.rs:63-70`) say when a refusal happens. VAR.7 and CL.8 carry it.
- O1: The background config refresh keeps throttling on a legacy root it cannot read, transient
  causes included. No step edits that path.
- O2: The test-isolation race (index-source builders read `OCX_ALLOW_YANKED` without the
  environment lock) is fixed in the builders, as TEST-ISO proposes. `EnvLock` is not re-entrant,
  so a builder takes the lock and no caller may hold it.
- Orchestrator decisions of 2026-12-13: `shell state` is internal (three internal leaves); a plain
  hang-up after connect exits 75; an invalid log filter is refused in `apply_env`; the 0.7.0
  tombstones stay until 1.0; the first failing successor candidate in list order decides the
  exit code; the CLI-JSON replacement text has no quotes. No question is left open by the
  planner; the one detail left to a step is whether `refresh_chain` has published the chain when
  a successor then fails (CL.5 records the answer).
- Section 4 above holds the other directions.

### 8. Facts the plan-fix pass read (2026-12-13)

Each fact names its anchor at `7508900e3` so a step can find it again.

- **Bazel targets.** Integration tests under `crates/ocx_schema/tests/` have one explicit
  `rust_test` target each in `crates/ocx_schema/BUILD.bazel` (the stanza of `golden_schemas`
  starts at line 186; `borrowed_vocabulary_matches_spec`, `docs_generator`, `schema_outputs`
  follow the same shape). No target exists for `tests/cli_fields.rs` or `tests/index_wire.rs`.
  The row rules are in the header of `crates/TEST_TARGET_MAP.toml` (lines 1-30: one row per
  target, hand-derived `cases`, a row lands in the commit that adds the target, and
  `bazel:build:drift` holds the row count equal to the target count). `help_surface` already has
  a target and a row (`crates/ocx_cli/BUILD.bazel:240`).
- **Other new test files.** No new acceptance module is added (new cases go into existing
  modules, so `ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py` is unchanged).
  `test/lint/test_machine_interface_page.py` is collected by pytest and needs only the
  `test/LINT_FLOOR` count. `website/tests/stability-policy.test.mjs` is listed in
  `website/package.json` and has no Bazel target.
- **The unreadable successor, config update.** `successor_out` is at
  `crates/ocx_cli/src/command/config_update.rs:441-466` (the `Unreadable` arm at 455-459); the plain
  run builds the report at about line 179 after `refresh_chain` (whose error returns first at
  about 148-156 and restores a held pause); `execute_check` is at 292-312 (`check_chain().await?`
  at 306, then `successor_out` at 308). The status enum is at
  `crates/ocx_cli/src/api/data/config_update.rs:85-95`, its notice match at 199, and a test that
  constructs the variant at 283.
- **The background refresh.** `tick_chain` is at `crates/ocx_package_manager/src/tasks/managed_config.rs:62-107`;
  its notify branch maps everything but an offered successor to `UpToDate`. The existing test
  `the_tick_on_a_legacy_root_whose_payload_cannot_be_read_throttles` is at
  `crates/ocx_package_manager/src/tasks/config_chain.rs:3040`.
- **Sigstore endpoint.** `UrlRejectionKind::Unresolvable` (exit 69, slug `endpoint_unresolvable`)
  is at `crates/ocx_oci/src/endpoint.rs:288-297`; the doc comments to fix are at
  `crates/ocx_sign/src/sign/error.rs:217-218` and `crates/ocx_sign/src/verify/error.rs:365-366`.
  `explanation/signing.mdx` holds no sentence that a rerun will not help (its only "rerun" is at
  line 208, about registry statuses), so the page needs no edit.
- **Sigstore 407 sites.** Rekor uploads at `crates/ocx_sign/src/sign/rekor.rs:193` and `:236`
  (transient check at 200 and 241), Fulcio at `crates/ocx_sign/src/sign/fulcio.rs:102`, the OIDC
  token request at `crates/ocx_sign/src/sign/oidc_ambient_inline.rs:124`, the Rekor key request at
  `crates/ocx_sign/src/verify/pipeline.rs:2003`, and the TUF fetch at
  `crates/ocx_sign/src/verify/trust_root.rs:175` (`tuf_fetch_failed` at 71 walks `source()`). The
  transient predicate is `is_transient_transport_error` at
  `crates/ocx_oci/src/transport_policy.rs:42`.
- **Environment labels.** `OnInvalid` is declared at `crates/ocx_env/src/lib.rs:65-70`. The five
  declarations are `crates/ocx_env/src/vars.rs:186` (`OCX_MIRRORS`), `:188` (`OCX_PATCHES`),
  `:352` (`OCX_LOG_LEVEL`), `:354` (`OCX_LOG_CONSOLE`) and `:501` (`OCX_AUTH_TYPE`, name
  `OCX_AUTH_{REGISTRY}_TYPE`); a declared label reads `on_invalid = Error` between the visibility
  and the propagation (for example `:35`). `apply_env` calls `ocx_env::check_declared()?` at
  `crates/ocx_cli/src/app/context_options.rs:183`; `check_hardening_env` is declared at
  `crates/ocx_cli/src/app/context.rs:1883` and called at `:261`. The `on_invalid` field of the
  `cli.json` entry is at `crates/ocx_schema/src/cli.rs:175-176`.
- **v0.6.8 log filter.** `git show v0.6.8:crates/ocx_cli/src/tracing_init/log_settings.rs` shows
  `build_env_filter` returning a boxed error (line 114) and `builder.parse(directives)?` at
  line 141; `git show v0.6.8:crates/ocx_cli/src/app.rs` shows `init_bypass_logging` at line 204.

## S1: Error slug renames, R03 ledger rows for the removed slugs

### Facts
- All 24 old slugs from the consolidated table (rows s00-s28, c10_error_slugs:x00) still exist at the head, so the count stays 24. `self_update_repository_not_found` was never one of them. 21 are in the v0.6.8 baseline (`crates/ocx_schema/contract/baseline/errors.json`); 3 are not (`index_root_digest_mismatch`, `index_root_not_found`, `lookup_io`) and need no ledger row.
- Result: 19 slugs get a new name and 5 old slugs merge onto 4 existing survivors. Old to new: `integration_namespace_invalid`>`integration_key_invalid`; `tlog_binding_mismatch`>`transparency_log_binding_mismatch`; `unsupported_tlog_entry_kind`>`unsupported_transparency_log_entry_kind`; `toolchain_home_not_absolute`>`project_dir_not_absolute`; `entrypoint_collision`>`entry_point_collision`; `ci_file_write`>`ci_output_file_write`; `index_root_{digest_mismatch,missing_field,not_found,not_object,parse}`>`root_document_*`; `toolchain_dir_inside_global_home`>`toolchain_dir_inside_global_toolchain_tree`; `unrecognized_interpreter`>`unrecognized_dynamic_loader`; `ambiguous_host_leaf`>`ambiguous_host_platform_manifest`; `no_host_leaf`>`no_host_platform_manifest`; `dependency_pinned_to_index`>`dependency_pinned_to_image_index`; `target_not_an_index`>`target_not_an_image_index` (two declaring sites); `index_named_by_digest`>`image_index_named_by_digest`; `lookup_io`>`blob_dir_io`. Merges: `digest_missing` and `missing_digest` > `pinned_identifier_missing_digest`; `invalid_trust_policy` > `trust_policy_invalid`; `package_manager_serialization` > `package_serialization`; `binding_not_declared` > `binding_not_found`.
- Declaring sites (slug attribute, one line each, the Rust variant names stay): `crates/ocx_package/src/error.rs:139` (integration), `:212` already `package_serialization`; `crates/ocx_package/src/libc_lint.rs:412`; `crates/ocx_package/src/publisher/publish_gate.rs:143`; `crates/ocx_package/src/publisher/copy.rs:41`; `crates/ocx_package_manager/src/error.rs:145` (serialization), `:206` (toolchain home), `:535` (digest_missing), `:547` (entrypoint); `crates/ocx_package_manager/src/managed_config/publish.rs:342` (inside the `rows(...)` list of `InvalidTrustPolicy`); `crates/ocx_sign/src/verify/error.rs:110` (target), `:569`, `:583` (tlog); `crates/ocx_sign/src/sign/error.rs:145`; `crates/ocx_index/src/trust_error.rs:95`, `:113`; `crates/ocx_index/src/catalog_verifier.rs:1321`, `:1323` (a test helper `slug()` with literals); `crates/ocx_announce/src/announce/error.rs:61`, `:75`, `:98`; `crates/ocx_project/src/error.rs:229`, `:243`, `:593`; `crates/ocx_shell/src/ci/error.rs:18`; `crates/ocx_config/src/lib.rs:605`; `crates/ocx_oci/src/blob_lookup.rs:66`; `crates/ocx_store/src/file_structure/error.rs:12`.
- Merge targets: `pinned_identifier_missing_digest` (`crates/ocx_oci/src/pinned_package_ref.rs:120`, summary "An identifier that must be pinned carries no digest"), `trust_policy_invalid` (`crates/ocx_sign/src/verify/error.rs:414`, "A trust policy entry is malformed"), `package_serialization` (`crates/ocx_package/src/error.rs:212`, "A package document could not be serialized"), `binding_not_found` (`crates/ocx_project/src/error.rs:639`, "The named binding does not exist in ocx.toml"). Exit codes already agree per pair (65, 78, 65, 79). `a_shared_slug_carries_one_description` (`crates/ocx_cli/src/exit.rs:381`) reds unless each merged row copies the target summary exactly. The 4 merge targets are in `ocx_oci`, `ocx_sign`, `ocx_package`, `ocx_project`, so no file of the target is touched.
- Summary rewordings the research asks for (new slug has no baseline, so no ledger effect): `project_dir_not_absolute` (now "The toolchain root baked into a launcher is not an absolute path": the value is the project directory), `ci_output_file_write` ("CI export file" to "CI output file", `crates/ocx_shell/src/ci/error.rs:18`), `root_document_digest_mismatch` ("A package root" to "A root document", `crates/ocx_index/src/trust_error.rs:95`). The `#[error]` text of `ToolchainHomeNotAbsolute` (`crates/ocx_package_manager/src/error.rs:203`) says "toolchain home"; it may follow, nothing pins it.
- `crates/ocx_launch/src/launch.rs` declares no slug. Its `project_dir` key and the `project_dir` field check (`launch.rs:191`, `:573`) already exist. It needs no change; drop it from the file set.
- Readers of old slugs in Rust (all must change): `crates/ocx_cli/src/exit/ocx_sign.rs:338`, `:1243` (target_not_an_index), `:1359`, `:1365` (tlog); `crates/ocx_cli/src/exit/ocx_index.rs:385`, `:399`; `crates/ocx_cli/src/exit/ocx_package_manager.rs:350` (no_host_leaf), `:454` (entrypoint_collision), `:69` (a test of `ToolchainHomeNotAbsolute`, name only, no slug); `crates/ocx_cli/src/exit/ocx_shell.rs:22`; `crates/ocx_cli/src/exit/ocx_store.rs:79`; `crates/ocx_cli/src/exit/ocx_package.rs:438`; `crates/ocx_cli/src/error_document.rs:196`; comments in `crates/ocx_package_manager/src/tasks/vendor.rs:239`, `:1252` (`no_host_leaf`); `crates/ocx_sign/src/verify/error.rs:233` (comment).
- Readers in tests: `test/tests/test_index_signature.py:394`, `:423`, `:775`, `:801`, `:811`; `test/e2e/test_index_signature_public.py:152`; `test/tests/test_sign.py:1392`; `test/tests/test_attest.py:1162` (docstring `:1142`); `test/tests/test_sign_platforms.py:712`; `test/tests/fixtures/cosign.py:281` and `test/tests/fixtures/cosign_matrix.py:269` (comments). No other module under `test/` or `test/lint` names an old slug (grep over `test`, `website/src`, `scripts`, `.claude/rules`, `.claude/skills`).
- Phase 1 already did: the errors document is at 2 (`crates/ocx_cli/src/error_document.rs:25-35`, doc comment already says the slug renames keep it; golden `$id` is `errors/v2.json`); schema URLs and consumers at v2 (`website/schema.taskfile.yml:36`, `website/tests/schemas-index.test.mjs:33`, `crates/ocx_schema/BUILD.bazel:92`, `crates/ocx_schema/tests/schema_outputs.rs:626`); the version-bump ledger row exists (`crates/ocx_schema/contract/ledger.toml:2010-2015`, R03 for index 438 `symlink_requires_tag`, `subjects = ["*"]`), and `version_violations` (`crates/ocx_sdkgen/src/compat.rs:1245-1260`) takes any non-`doc` entry listing `"*"` as the bump, so the new R03 rows need no further bump.
- Ledger today: 26 `errors` rows. 8 are stale `doc` rows once their slug leaves: baseline `x-ocx-enum` indexes 105 (`entrypoint_collision`), 165, 166, 167 (`index_root_*`), 172 (`integration_namespace_invalid`), 462 (`toolchain_dir_inside_global_home`), 472 (`toolchain_home_not_absolute`), 503 (`unrecognized_interpreter`) in `crates/ocx_schema/contract/ledger.toml:107-255`. The other 17 `doc` rows point at slugs that stay. The compat differ gives code R03 for a removed enum entry carrying `exit_code` (`compat.rs:522-530`). Needed: one `R03` row per released old slug, pointer `/$defs/ErrorDetail/x-ocx-enum/<baseline index>`, subjects `["*"]`: 3 (`ambiguous_host_leaf`), 29 (`binding_not_declared`), 44 (`ci_file_write`), 86 (`dependency_pinned_to_index`), 95 (`digest_missing`), 105, 162 (`index_named_by_digest`), 165, 166, 167, 172, 202 (`invalid_trust_policy`), 262 (`missing_digest`), 272 (`no_host_leaf`), 303 (`package_manager_serialization`), 443 (`target_not_an_index`), 458 (`tlog_binding_mismatch`), 462, 472, 503, 514 (`unsupported_tlog_entry_kind`). That is 21 rows. Indexes are baseline positions and do not move.
- Generated and not committed by this package: `crates/ocx_cli/src/exit/detail_rows.txt` (hand-ordered rows `slug<TAB>Code<TAB>summary`, sorted; read by `detail_rows_snapshot_matches_the_registry`, `crates/ocx_cli/src/exit.rs:~430`), `crates/ocx_schema/tests/golden/errors.json`, `crates/ocx_sdkgen/tests/golden/rust/{types,exit}.rs` (enum variants derive from slugs), `website/src/content/docs/reference/exit-codes.md`. The baseline file is not touched (it rotates at the tag).

### Step 1: Rename the 24 error slugs where they are declared and in their unit tests
- Files: `crates/ocx_package/src/error.rs`, `crates/ocx_package/src/libc_lint.rs`, `crates/ocx_package/src/publisher/publish_gate.rs`, `crates/ocx_package/src/publisher/copy.rs`, `crates/ocx_package_manager/src/error.rs`, `crates/ocx_package_manager/src/managed_config/publish.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs` (two comments), `crates/ocx_sign/src/verify/error.rs`, `crates/ocx_sign/src/sign/error.rs`, `crates/ocx_index/src/trust_error.rs`, `crates/ocx_index/src/catalog_verifier.rs`, `crates/ocx_announce/src/announce/error.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_shell/src/ci/error.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_store/src/file_structure/error.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/{ocx_sign,ocx_index,ocx_package_manager,ocx_shell,ocx_store,ocx_package}.rs`, `crates/ocx_cli/src/error_document.rs`.
- Red first: `crates/ocx_cli/src/exit.rs::renamed_detail_slugs_are_registered_under_the_new_name` (new test beside `a_shared_slug_carries_one_description`): collects `detail_registry()` slugs and asserts none of the 24 old slugs is present and each of the 23 distinct new names is present (the 19 renamed plus 4 survivors, which also pins the merges); red today because every old slug is registered and 19 new names are absent. Also flip the existing assertions first, each red today: `crates/ocx_cli/src/exit/ocx_package.rs:438` (`image_index_named_by_digest`), `crates/ocx_cli/src/error_document.rs:196`, `crates/ocx_cli/src/exit/ocx_package_manager.rs:454`, `crates/ocx_cli/src/exit/ocx_shell.rs:22`, `crates/ocx_cli/src/exit/ocx_store.rs:79` (`pinned_identifier_missing_digest`).
- Change: 1. Edit the slug attribute at each declaring site above. 2. Merged rows (`digest_missing`, `missing_digest`, `invalid_trust_policy`, `package_manager_serialization`, `binding_not_declared`): change slug and replace summary with the target's text verbatim. 3. Apply the three summary rewordings from Facts. 4. Update the literal slugs in the `crates/ocx_cli/src/exit/*.rs` tests, `catalog_verifier.rs:1321-1323` and the comments listed. 5. Locally regenerate `detail_rows.txt` (render with the `rendered_detail_rows` order: `slug\tCode\tsummary`, sorted) only to run the snapshot test; restore it before the commit if the integration step owns it.
- Test: `cargo test -p ocx --lib exit:: error_document:: && cargo test -p ocx_index --lib catalog_verifier && cargo test -p ocx_package_manager --lib error`
- Commit subject: `feat(errors)!: rename 19 error slugs to the glossary names and merge five duplicate slugs into four`

### Step 2: Move the acceptance tests to the new slugs
- Files: `test/tests/test_index_signature.py`, `test/e2e/test_index_signature_public.py`, `test/tests/test_sign.py`, `test/tests/test_attest.py`, `test/tests/test_sign_platforms.py`, `test/tests/fixtures/cosign.py`, `test/tests/fixtures/cosign_matrix.py`, `.claude/artifacts/adr_exit_code_taxonomy.md` (rows at `:96` and `:117` name `unsupported_tlog_entry_kind`).
- Red first: `test/tests/test_sign.py` (the case asserting `envelope["error"]["detail"] == "target_not_an_image_index"` at `:1392`): the `sign --platform` on a single-manifest reference now answers `target_not_an_index`; red today. Same for `test_attest.py:1162` and `test_sign_platforms.py:712`; `test_index_signature.py` cases at `:394`, `:423`, `:775`, `:811` red on `root_document_digest_mismatch` and `root_document_not_found`. The `:801` line asserts the old slug is absent from stdout: flip it to the new slug or the check turns vacuous.
- Change: 1. Replace each old literal with the new slug (lines in Facts); fix the docstring and comments. 2. Reword the two ADR rows to the new slug name. 3. `test/e2e/test_index_signature_public.py:152` is an owner-run e2e case; edit the literal only, run nothing.
- Test: `cd test && uv run pytest tests/test_sign.py tests/test_attest.py tests/test_sign_platforms.py tests/test_index_signature.py -k "image_index or platform_on_a_single or root_document or tampered" -v`. Filtered run: iteration evidence only, the full modules are the verdict.
- Commit subject: `test: acceptance cases read the renamed error slugs`

### Step 3: Replace the 8 stale `doc` rows with 21 R03 rows
- Files: `crates/ocx_schema/contract/ledger.toml`.
- Red first: `crates/ocx_sdkgen/tests/compat_gate.rs::the_live_goldens_hold_against_the_baseline_and_the_ledger` (line 693), after a local regeneration of `errors.json` with the step 1 tree: it reports 21 unacknowledged R03 findings and 8 stale entries; red until the ledger moves. Red today means: with the head goldens the 8 rows are live, so the test is green today and red only after step 1; state this order to the worker.
- Change: 1. Delete in place the 8 `doc` tables for baseline indexes 105, 165, 166, 167, 172, 462, 472, 503 (`ledger.toml:107-255`). 2. Append 21 `[[break]]` tables, `document = "errors"`, `subjects = ["*"]`, `rule = "R03"`, pointer per index in Facts, reason naming the old and the new slug ("`index_root_parse` is now `root_document_parse`; the old slug is gone"). Append, do not insert mid-file, so a union merge with parallel packages holds.
- Test: `cargo test -p ocx_sdkgen --test compat_gate` (after `cargo run -p ocx_schema -- errors` rewrites the golden locally, then restore the golden)
- Commit subject: `chore(contract): acknowledge the 21 removed error slugs in the ledger`

### Already done in phase 1
- Errors document at v2, `ERRORS_SCHEMA_VERSION = 2` (`crates/ocx_cli/src/error_document.rs:34`), the "renames keep it" doc comment (`:28-33`), v2 schema URLs and the website/Bazel wiring (see Facts). No version bump in S1.
- R03 ledger row for `symlink_requires_tag` (`ledger.toml:2010-2015`), which already supplies the errors bump the gate demands.
- `PendingWork` 88 and the exempt rule in `every_exit_code_carries_at_least_three_distinct_detail_slugs` (`exit.rs:~307`). Renames change no code, so no code gets under three slugs (each renamed slug stays under its code).

### Outside the file set
- Listed but need no change: `crates/ocx_launch/src/launch.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/BUILD.bazel`, `crates/ocx_schema/tests/schema_outputs.rs`, `website/schema.taskfile.yml`, `website/tests/schemas-index.test.mjs` (all already at v2). `.agents/docs-baseline/inventory/**` holds old-docs inventories, a record, not a reader.
- Integration regenerates: `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_schema/tests/golden/errors.json`, `crates/ocx_sdkgen/tests/golden/rust/{types,exit}.rs`, `website/src/content/docs/reference/exit-codes.md`.
- Historical artifacts (`plan_signing_dogfood_index_signing.md`, `adr_sbom_attestations.md`, `system_design_package_export_import.md`, `fix_wp*`) name old slugs as records; left as written. `.claude/rules/**` and `website/src/content/docs/**` other than exit-codes.md name none.
- `test/tests/test_index_signature.py` is edited only here as far as established; other packages' use of the module is not established. Propose S1 as owner in phase 2.

### Reversed decisions
- `adr_exit_code_taxonomy.md:96,117` use `unsupported_tlog_entry_kind` as an example slug for the 65 genus: rewrite to `unsupported_transparency_log_entry_kind` (step 2).
- The "slug is not a published-format key (R11)" and the stale-`doc`-row decisions pinned in `ledger.toml:107-255` (reworded summary, same slug) end: the slug no longer exists, so the rows become R03 (step 3).
- `ToolchainHomeNotAbsolute` summary says toolchain root; the research ruled the value is the project directory (step 1).

### Risks
- `detail_rows_snapshot_matches_the_registry` and the golden tests go red on any commit that renames a slug without the generated files. Plan section 7 (amended) says no pipeline commits them; `.agents/memory/hex.md` says the opposite for contract waves. Not established which governs; the orchestrator decides before step 1. Until then the narrow test command above filters that test out in practice (it is not in the listed filters).
- Integration must regenerate the SDK golden: `crates/ocx_sdkgen/tests/golden/rust/types.rs` carries variant names derived from slugs (for example `IntegrationNamespaceInvalid`), so the SDK enum members rename too. Consumers (ocx-sdk-python slug enum) are outside this repo; not established whether the Python SDK golden or other SDK targets exist beyond `golden/rust`.
- Ledger indexes are baseline positions: valid only while `baseline/errors.json` is not rotated. A rotation before the merge makes the 21 rows stale.
- X-TRIAGE edits `crates/ocx_cli/src/exit/` and the same `detail_rows.txt`; plan order is S1 first. `catalog_verifier.rs` is touched again by WS4 (phase 4).
- Step 3's red state needs a locally regenerated golden; with the committed goldens the gate stays green until integration, so the red-first claim cannot be shown from committed files alone.
- The e2e file `test/e2e/test_index_signature_public.py` runs against the public index in an owner lane; its edit is unproven here.

## X-TRIAGE: Exit code triage of issues 569 and 276 (which failures are 75 retry and which are 69 unavailable)

### Facts
- The package file list (`crates/ocx_cli/src/exit/`) is not where the classification lives. `crates/ocx_cli/src/exit/*.rs` holds only tests and the chain walk; the verdicts are `#[exit(...)]` rows on the error types in `crates/ocx_oci`, `crates/ocx_index`, `crates/ocx_announce` and `crates/ocx_sign`. `crates/ocx_cli/src/exit/detail_rows.txt` is generated (628 rows; 11 slugs under 69, 26 under 75, 9 under 80 at the head).
- Root cause of 276: `is_transient_transport_error` is `(is_connect() || is_timeout()) && !is_tls_certificate_refusal()` (`crates/ocx_oci/src/transport_policy.rs:42`). `registry_error` sends only that predicate to `RegistryTransient` (`crates/ocx_oci/src/client/native_transport.rs:94`); a reset after the connection is up is neither, so it falls to `ClientError::Registry` (69, slug `registry_unavailable`, `crates/ocx_oci/src/client/error.rs:162`). The push retry reads the same verdict (`native_transport.rs:858`: `!matches!(mapped, ClientError::RegistryTransient(_))` stops the retry), so one change fixes the exit code and the internal retry.
- The decision being reversed: commit `cc06c31d4` and its tests say a peer that accepts the connection and then drops it stays 69 ("the ladder retries it, the exit code does not"). Pinned at `crates/ocx_oci/src/transport_policy.rs:419` (case "hang-up after connect" expects false), `crates/ocx_cli/src/exit/ocx_announce.rs:638` (`hangup_after_connect_transport_failure_maps_to_unavailable`), `crates/ocx_cli/src/exit/ocx_index.rs:229` and `:242` (`terminal_index_failures_classify_as_unavailable`, case "hang-up after connect"), and `crates/ocx_test_support/src/net.rs:13` (`serve_hangup` doc: "neither a connect nor a timeout error").
- The one predicate has five other readers, so a widening reaches all of them: registry (`native_transport.rs:94`), index (`crates/ocx_index/src/error.rs:505`, `is_transient_transport`, read by `http_failure` at `:537` and by `crates/ocx_package/src/prune.rs:400`), forge (`crates/ocx_announce/src/forge/error.rs:419`, `transport_row`), and four Sigstore sites that pick `TransparencyLogUnavailable` or `OidcTokenUnavailable` over a 69-class kind (`crates/ocx_sign/src/sign/rekor.rs:200` and `:241`, `crates/ocx_sign/src/sign/oidc_ambient_inline.rs:130`, `crates/ocx_sign/src/verify/pipeline.rs:2008`). `is_retryable_transport_error` (`transport_policy.rs:34`, "all but builder and refused certificate") already covers the wider set for the retry ladder.
- Root cause of 569 point 2 (proxy 407): reqwest 0.13.5 dials through hyper-util 0.1.21, whose tunnel raises `TunnelError::ProxyAuthRequired` (display text `tunnel error: proxy authorization required`) as a connect error. `TunnelError` is not exported (the `tunnel` module is private; only `Tunnel` is), so it cannot be downcast; match on the `Display` text of the source chain, as `is_tls_certificate_refusal` does (`transport_policy.rs:50`). Because it is a connect error it passes `is_transient_transport_error` and exits 75 on registry, index and forge.
- Root cause of 569 point 1 (Sigstore DNS): `SsrfError::Resolution` is 75, slug `host_resolution_failed` (`crates/ocx_oci/src/ssrf.rs:38`). `From<SsrfError> for UrlRejection` maps it to `UrlRejectionKind::Unresolvable` (69, slug `endpoint_unresolvable`; `crates/ocx_oci/src/endpoint.rs:314` and `:288`). Both `SignErrorKind::InvalidEndpointUrl` (`crates/ocx_sign/src/sign/error.rs:218`) and `VerifyErrorKind::InvalidEndpointUrl` (`crates/ocx_sign/src/verify/error.rs:366`) delegate to it, and their doc comments say "Exit 64, or 69 when the host does not resolve". Commit `cc06c31d4` left it at 69 on purpose and named issue 569.
- Phase 1 state that applies: `error.retryable` is true exactly for `temp_fail` (`crates/ocx_cli/src/error_document.rs:106`; docs `website/src/content/docs/reference/machine-interface.md:100`, `integration/scripts-and-json.mdx:82`). The errors document is at version 2 and is not bumped again. The plan (section 2) says both issues are settled in this series; the ADR (`adr_interface_freeze.md:335`) says each gets one classification change. The direction is not recorded for any of the three points; the steps below carry my recommendation (see Risks).

### Step 1: Classify a connection that died after it was established as retryable (issue 276)
- Files: `crates/ocx_oci/src/transport_policy.rs`, `crates/ocx_oci/src/client/native_transport.rs`, `crates/ocx_test_support/src/net.rs`, `crates/ocx_cli/src/exit/ocx_announce.rs`, `crates/ocx_cli/src/exit/ocx_index.rs`
- Red first: `crates/ocx_oci/src/client/native_transport.rs`::`a_connection_reset_after_connect_is_a_transient_registry_fault` (new, next to `a_failed_https_connect_names_both_ways_to_allow_plain_http` at `:1162`): the helper `serve_reset` (new, `ocx_test_support::net`: accept, read a little, set `SO_LINGER` to 0 and drop, which sends an RST) is the peer; a POST with a body must fail, and `registry_error(error.into())` must satisfy `matches!(mapped, ClientError::RegistryTransient(_))`. Red today because the failure is neither `is_connect()` nor `is_timeout()`, so `mapped` is `ClientError::Registry`. Write a second red case for the retry: a `do_push_blob` against a peer that resets once then answers must attempt twice (red today: `native_transport.rs:858` stops at the first attempt). Which reqwest kind a reset produces (`is_body`, `is_request`, or a hyper `IncompleteMessage` with no io error in the chain) is not established; the worker prints `error_chain` first and picks the predicate from what it sees.
- Change: 1. In `transport_policy.rs:42`, widen `is_transient_transport_error` to "connect, timeout, or an established connection that died" (the issue proposes `is_body()` / `is_request()` plus a source-chain walk for `io::ErrorKind::{ConnectionReset, BrokenPipe, UnexpectedEof}`); keep `is_builder()` and the certificate refusal out. Rewrite the doc comments at `:38-41` and on `is_retryable_transport_error` (`:30-33`) so they no longer say the exit narrower than the ladder. 2. Flip the pinned tests: the "hang-up after connect" row at `transport_policy.rs:419` onward, `ocx_announce.rs:638` (rename to `...maps_to_temp_fail`, expect `TempFail`), `ocx_index.rs:229-248` (move the hang-up case out of the 69 list into the 75 test) and the `serve_hangup` doc at `net.rs:13`. Keep the refused certificate, the builder error and the redirect refusal at 69. 3. Fix the doc text that states the old split: `crates/ocx_index/src/error.rs:493-497`, `crates/ocx_announce/src/forge/error.rs:416` ("A connect or timeout fault"), `native_transport.rs:68`.
- Test: `cargo test -p ocx_oci transport_policy && cargo test -p ocx_oci native_transport::tests::a_connection_reset && cargo test -p ocx exit::ocx_announce exit::ocx_index`
- Commit subject: `fix(exit)!: a connection reset after connect exits 75 instead of 69 so a retrying CI loop and the push retry both fire`

### Step 2: A proxy that refuses the tunnel with 407 is an authentication failure (issue 569, point 2)
- Files: `crates/ocx_oci/src/transport_policy.rs`, `crates/ocx_oci/src/client/native_transport.rs`, `crates/ocx_announce/src/forge/error.rs`, `crates/ocx_index/src/error.rs`, `crates/ocx_cli/src/exit/ocx_oci.rs`, `crates/ocx_cli/src/exit/ocx_announce.rs`, `crates/ocx_cli/src/exit/ocx_index.rs`
- Red first: `crates/ocx_oci/src/transport_policy.rs`::`a_proxy_407_is_neither_transient_nor_retryable_by_exit` (new; a loopback proxy from `ocx_test_support::net::serve_canned` answering `HTTP/1.1 407 Proxy Authentication Required\r\n\r\n` to the CONNECT, client built with `reqwest::Proxy::all`): `is_proxy_auth_refusal(&error)` is true and `is_transient_transport_error(&error)` is false. Red today because the helper does not exist and the connect error is transient. Plus `native_transport.rs`::`a_proxy_407_maps_to_authentication`: `matches!(registry_error(error.into()), ClientError::Authentication(_))`.
- Change: 1. Add `is_proxy_auth_refusal` to `transport_policy.rs` (chain walk on the text `proxy authorization required`, with a comment that the hyper-util type is private) and exclude it in `is_transient_transport_error`, so no transport reports it as 75. 2. Registry: add an arm before the connect arm at `native_transport.rs:94` mapping it to `ClientError::Authentication` (80, existing slug `registry_auth_failed`). 3. Forge: make `transport_row` (`forge/error.rs:94`, `:417`) a three-row pick `[auth, transient, failed]`, reusing the existing slug `forge_auth_failed`. 4. Index: add an `AuthError` row to `IndexHttpFailed` (`crates/ocx_index/src/error.rs:395`, `http_failure` at `:537`) with a new slug (name chosen by the worker, in the style `index_proxy_auth_failed`); 80 already has 9 slugs, so the three-slug rule is untouched. 5. Sigstore sites: only the exclusion applies; they fall to their existing 69-class kind. Whether they should be 80 is not decided (Risks).
- Test: `cargo test -p ocx_oci transport_policy::tests::a_proxy_407 native_transport::tests::a_proxy_407 && cargo test -p ocx_announce forge::error && cargo test -p ocx_index error && cargo test -p ocx exit::`
- Commit subject: `fix(exit)!: a proxy that refuses the tunnel with 407 exits 80 instead of 75 so a retrying CI loop stops`

### Step 3: Make an unresolvable Sigstore endpoint retryable like an unresolvable registry (issue 569, point 1)
- Files: `crates/ocx_oci/src/endpoint.rs`, `crates/ocx_sign/src/sign/error.rs`, `crates/ocx_sign/src/verify/error.rs`, `crates/ocx_cli/src/exit/ocx_oci.rs`, `crates/ocx_cli/src/exit/ocx_sign.rs`
- Red first: `crates/ocx_cli/src/exit/ocx_oci.rs`::`a_url_rejection_carrying_a_resolution_failure_classifies_as_temp_fail` (the existing test at `:366-396` renamed and its two `Unavailable` assertions turned into `TempFail`): `unresolvable.exit_code() == ExitCode::TempFail`. Red today because `UrlRejectionKind::Unresolvable` is `Unavailable`. Companion edit in `crates/ocx_cli/src/exit/ocx_sign.rs`: `an_endpoint_url_that_does_not_resolve_maps_to_unavailable` (`:~150`) expects `TempFail`.
- Change: 1. In `endpoint.rs:288`, change `UrlRejectionKind::Unresolvable` to `TempFail` and update the doc comments at `endpoint.rs:~300` ("64, or 69"), `sign/error.rs:217`, `verify/error.rs:365`. The slug `endpoint_unresolvable` keeps its name. 2. Drop the "stays 69" note in the doc of `SsrfError::Resolution` neighbours if present. 3. The user doc claim from the issue (`signing.md` "a rerun will not help") is not in the tree at the head: `git grep` finds no such sentence in `website/src/content/docs/explanation/signing.mdx`; nothing to edit by hand (the generated `reference/exit-codes.md` moves the row).
- Test: `cargo test -p ocx exit::ocx_oci exit::ocx_sign`
- Commit subject: `fix(exit)!: a Sigstore endpoint whose host does not resolve exits 75 instead of 69, as an unresolvable registry host already does`

### Already done in phase 1
- `error.retryable` exists and is derived from the kind only (`crates/ocx_cli/src/error_document.rs:106`), errors document at version 2; no step touches the document shape or version.
- `SsrfError::Resolution` already exits 75 for registries (commit `cc06c31d4`, before the freeze); the registry half of issue 569 point 1 is done.
- Nothing in phase 1 changed the 69/75 split itself.

### Outside the file set
- Generated, regenerated once by integration, not by a step: `crates/ocx_cli/src/exit/detail_rows.txt` (step 3 moves `endpoint_unresolvable` from 69 to 75; step 2 adds one 80 row), `crates/ocx_schema/tests/golden/errors.json`, `crates/ocx_schema/contract/baseline/errors.json`, `crates/ocx_sdkgen/tests/golden/rust/types.rs` (slug enum), `website/src/content/docs/reference/exit-codes.md` (tables at `## 69` and `## 75`), and `crates/ocx_schema/contract/ledger.toml` if the compat gate asks for an entry for the slug-to-code move. A worker regenerates locally to run checks and restores before the commit.
- `crates/ocx_test_support/src/net.rs` (new `serve_reset`) is not on the list; it belongs to step 1 only.
- Prose that names the split: `website/src/content/docs/integration/scripts-and-json.mdx:82` and `reference/machine-interface.md:100` already state the rule generically; no edit needed.
- Acceptance readers of the codes: `test/tests/test_exit_codes.py:190` and `test/tests/test_proxy_registry.py:242` expect 75 for refused connects and a dead proxy, which stay 75; no acceptance module pins a hang-up, a 407 or an unresolvable Sigstore host. No acceptance module is shared with another package.
- Files on the original list that need no change: `crates/ocx_cli/src/exit/classify.rs` (its 69/75 cases at `:194-224` and `:659` use unaffected kinds), `crates/ocx_cli/src/exit/ocx_sign.rs` other than the step 3 test.

### Reversed decisions
- `crates/ocx_oci/src/transport_policy.rs:419` and its doc (`:38-41`): "only a refused or timed-out connect is transient; a hang-up exits 69" becomes "a connection that died after it was established is transient too".
- `ocx_announce.rs:638`, `ocx_index.rs:229`: "hang-up after connect stays 69" becomes 75. Commit `cc06c31d4` body ("A peer that accepts the connection and then drops it stays 69") is history and stays.
- `crates/ocx_oci/src/endpoint.rs:288`, `ocx_cli/src/exit/ocx_oci.rs:366`, `ocx_sign.rs:~150`: "an endpoint that does not resolve is unavailable, not a usage error (69)" becomes 75.
- 407 on the tunnel: "every connect error is transient, the registry has always behaved this way" (issue text) becomes 80.

### Risks
- The direction for the three points is now ruled: R25 and R26 make the Sigstore endpoint 75 and every 407 80 (section 7). Step 3 below is SX.5.
- A plain hang-up after connect also exits 75 (decided 2026-12-13, issue 276): the three hang-up tests flip at their sites (`crates/ocx_cli/src/exit/ocx_index.rs:198`, `crates/ocx_oci/src/transport_policy.rs:420-476`, `crates/ocx_cli/src/exit/ocx_announce.rs:637`). The worker still prints the error chain first and picks the predicate from it; if a hang-up carries no io error, the predicate widens to cover it.
- Step 1 and step 3 are observable by a released consumer (ocx-mirror's push retry reads 75; the freeze makes `retryable` permanent), so both carry `!`; step 2 moves 75 to 80 for registry, forge and index and is also a `!`.
- The Sigstore sites (`rekor.rs`, `oidc_ambient_inline.rs`, `verify/pipeline.rs`) share the widened predicate: a reset against Rekor or the OIDC endpoint becomes `TransparencyLogUnavailable` / `OidcTokenUnavailable` (75). Not checked whether a test pins a Rekor hang-up at 69; grep `crates/ocx_sign` tests for `serve_hangup` before the commit.
- A 407 at the Sigstore, OIDC and TUF clients is made 80 by R26 (SX.6): a new kind per family (`ProxyAuthRefused`, slug `sigstore_proxy_auth_failed`) and one arm before the transient arm at each site. The earlier reading "only de-transiented" is void.
- The reqwest/hyper-util text match depends on `proxy authorization required` in hyper-util 0.1.21; a bump can change it. The red test is the guard.
- Shares `crates/ocx_cli/src/exit/` with S1; S1 must land first (the plan orders S1 then X-TRIAGE). No other package dependency. `detail_rows.txt` and `errors.json` merge conflicts with S1 are resolved by regeneration.
- No cargo run was possible here; every test name and line anchor above was read, none executed.

## STAB-HELP: stability rows, the (experimental) help prefix, and the help sweep for renamed keys and statuses

### Facts
- No runtime gate exists and none is built. `OCX_EXPERIMENTAL`, `experimental_not_enabled` and `stability::gate` appear in no source, test, doc script or website page (grep of the whole tree at 7508900e3; they appear only in the plan, the ADR and research notes as rejected). `test/tests/test_experimental_gate.py` does not exist and must not be created. The design text for WP6 (gate body, env var, module fixtures that set the variable) is void by the plan ruling.
- `crates/ocx_cli/src/command/stability.rs:9-14` holds `Stability {Stable, Experimental, Internal}`, `as_str` (:17-24), and `Leaf::stability()` (:27-33), a stub that returns `Stable` for every leaf (`let _ = self;` at :30). Its test `every_leaf_is_stable` (:46-51) pins that stub. `pub mod stability;` is at `crates/ocx_cli/src/command.rs:92`. Nothing else calls `Leaf::stability()` yet (CLI-JSON, D2 and D1 will).
- Leaves to flag, from `crates/ocx_cli/src/command/leaf.rs`: experimental `Vendor`, `Export`, `Import`, `PackageVendor`, `PackageExport`, `PackageImport` (declared :44-45, :72-73, :85, :107); internal `LauncherExec`, `LauncherShim` (:54-55; the group is hidden at `crates/ocx_cli/src/command/launcher.rs:23`). Every other leaf stays stable. `Leaf::ALL` (leaf.rs:25) and the clap-tree walk pattern `Command::augment_subcommands(clap::Command::new("ocx"))` plus `find_subcommand` over `Leaf::path()` already exist in `leaf.rs:645-661` and are the model for the new test.
- The clap `about` of a leaf is the `///` line on the variant, and the long help is the explicit `long_about`. Both must open with `(experimental) `. Sites: `crates/ocx_cli/src/command.rs:334` and :336 (vendor), :427 and :429 (export), :442 and :444 (import); `crates/ocx_cli/src/command/package.rs:175` and :177 (package export), :192 and :194 (package import), :415 and :417 (package vendor). Internal leaves get no help prefix: the level is a label in `cli.json` only (ADR, section "Stability levels").
- Stale help sentences (the key, status or word was renamed in phase 1 and the sentence still uses the old one). New names verified in `crates/ocx_cli/src/api/data/*.rs`:
  - `command.rs:168` clean: `kind`, `dry_run`, `path`, `held_by`. `dry_run` is gone; `status` (`deleted`, `would_delete`, `skipped_held`) replaces it (`api/data/clean.rs:41-68`).
  - `command.rs:203` about: `shell` and `home`. The key is `ocx_home` (`api/data/about.rs:36`); `default_registry` (:20) is also emitted.
  - `command.rs:471` status: `lock` (with `current` ...). `current` is now the enum `current`, `stale`, `no_lock` (`api/data/status.rs:74-132`); say so.
  - `package.rs:47` attest: `bundle_digest` is now `payload_digest` (`api/data/attestation.rs:34`).
  - `package.rs:203` import: reported as `conflict` is now `skipped_conflict` (`api/data/export.rs:27`).
  - `package.rs:286` and :290 push: `annotations_written` is now `annotations`; `aliases_written` is now `default_tags_written` (`api/data/push.rs:73-82`).
  - `package.rs:326`, :334-339 sbom: `summary.verification` is now top-level `verification`; `summary.status` is now `status`; `success` is now `succeeded`; refused rows carry `message` and `detail`, not `reason` and `reason_kind`; the counts moved to `candidate_counts` (`api/data/sbom.rs:18-76`, :150-157).
  - `package.rs:476` verify: `rekor_log_index` is now `transparency_log_index` (`api/data/verification.rs:52`).
  - `config.rs:38`, :43, :44 config setup: `already_adopted` is now `unchanged`; `dirty` is now `skipped_dirty` (`api/data/self_setup.rs:206-230`, shared type).
  - `config.rs:131-132` config test: `registry_default` is now `default_registry` (`api/data/config_test.rs:57`).
  - `self_group.rs:112-127` self setup: root status `completed`, `no_op`, `skipped` are now `written`, `unchanged`, `skipped_dirty` (`api/data/self_setup.rs:15-24`); `shims` is now `env_files` (:374); profile `outcome` is now `status` with `written`, `unchanged`, `skipped_dirty`, `skipped_unwritable` (:47-57); `managed_config.status` words `already_adopted` and `dirty` are now `unchanged` and `skipped_dirty`.
  - `patch.rs:46` patch sync: failed row `reason` is now `message` (`api/data/patch_sync.rs:76`). `patch.rs:121-127` patch why: rule `outcome` is now `status`, `reason` is now `message`, the unannotated-bases list is `unannotated_bases`, and the item keys are `key`, `rule`, `companion` (the old `variable`) (`api/data/patch_why.rs:16-24`, :222).
- Sentences already current (no edit): `self update` JSON words (`self_group.rs:160-168`), `config update` (`config.rs:54-72`), exit-code sentences in `command.rs` and `package.rs` that name 64, 65, 78, 79, 81, 88 (read against the phase-1 exit moves, none contradicts them). `package inspect` keys `platform`, `packages`, `env` match `crates/ocx_package/src/report.rs:438-442`. No help sentence in the listed files names a slug that S1 renames (grep of all 24 old slugs over `command.rs` and `command/`: no hit).
- Generated text that carries these sentences: `crates/ocx_schema/tests/golden/cli.json` (summaries), `crates/ocx_sdkgen/tests/golden/rust/commands.rs` (summaries), and the reference pages `website/src/content/docs/reference/command-line/{commands,config,self,patch,package-consuming,package-publishing}.md`.
- Help guards that already run over the whole tree and stay green: `cli_help_text_is_ascii` and `cli_help_text_has_no_internal_references` (`crates/ocx_cli/src/app.rs:890-1040`); `(experimental)` is plain ASCII.

### Step 1: Fill the stability rows and label the six experimental commands
- Files: `crates/ocx_cli/src/command/stability.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/package.rs`.
- Red first: `crates/ocx_cli/src/command/stability.rs`::`the_levels_are_six_experimental_two_internal_rest_stable`: asserts `leaf.stability()` equals `Experimental` for exactly `Vendor`, `Export`, `Import`, `PackageVendor`, `PackageExport`, `PackageImport`, `Internal` for exactly `LauncherExec`, `LauncherShim`, and `Stable` for every other entry of `Leaf::ALL`; red today because the stub returns `Stable` for all (stability.rs:29-32). Second test, `an_experimental_leaf_opens_its_help_with_the_prefix_and_no_other_leaf_does`: for each leaf, walk the clap tree as leaf.rs:645-661 does; assert `get_about()` and (when present) `get_long_about()` start with `(experimental) ` exactly when `stability()` is `Experimental`, and that no other leaf's help starts with `(experimental)`. It goes red as soon as the rows exist and stays red until the prefix is added; show it red once by running it after the rows and before the prefix edit.
- Change:
  1. `stability.rs:27-33`: replace the stub with a `match self` that names the six experimental and three internal leaves (`launcher exec`, `launcher shim`, `shell state`) and ends in `_ => Stability::Stable` (every family defaults to stable; the ADR makes `launcher` and `shell state` internal). Keep it a `const fn`; keep the doc comment, and say there that the level is a label with no runtime gate. Replace `every_leaf_is_stable` (:46-51) with the two tests above.
  2. `command.rs:334` and :336, :427 and :429, :442 and :444: put `(experimental) ` at the start of the `///` about and of the first sentence of each `long_about`. Keep the about short (the help rule asks for about 70 characters; these were already above it; shorten the wording where it costs nothing).
  3. `package.rs:175` and :177, :192 and :194, :415 and :417: the same.
- Test: `cargo test -p ocx --lib command::stability`
- Commit subject: `feat(cli): vendor, export, import and their package forms are labelled experimental in help, and the launcher commands internal`

### Step 2: Sweep the stale key and status words out of `command.rs`, `package.rs` and the `package which` help
- Files: `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/package.rs`, `crates/ocx_cli/src/command/which.rs`.
- Red first: `crates/ocx_cli/src/command.rs` (existing `mod tests`, :560)::`help_names_no_retired_report_word`: a table of (command path, retired token) rows, each looked up in `get_long_about().or(get_about())` of the leaf found by path; assert the token is absent. Rows for this step: (`clean`, `` `dry_run` ``), (`about`, `` `shell` and `home` ``), (`package attest`, `` `bundle_digest` ``), (`package import`, `` `conflict` ``), (`package push`, `` `annotations_written` ``), (`package push`, `` `aliases_written` ``), (`package sbom`, `` `summary.verification` ``), (`package sbom`, `` `summary.status` ``), (`package sbom`, `` `reason_kind` ``), (`package verify`, `` `rekor_log_index` ``). Also a short list of required tokens: (`status`, `` `no_lock` ``), (`clean`, `` `skipped_held` ``). Red today because each retired token is present at the anchors listed in Facts. `which.rs` is a doc comment on a struct, so check its text with a plain `contains` on the same walker.
- Change: apply each edit named in Facts for `command.rs` (:168, :203, :471) and `package.rs` (:47, :203, :286, :290, :326, :334-339, :476). In `which.rs:28` change the `jq` example to read the `items` array (`.items[].path`); the report is `items` since `api/data/paths.rs:29-31`. Keep each sentence complete and in the register of the surrounding text; do not add migration prose.
- Test: `cargo test -p ocx --lib command::tests::help_names_no_retired_report_word`
- Commit subject: `docs(cli): help for clean, about, status, package attest, import, push, sbom, verify and which names the current report keys and statuses`

### Step 3: Sweep `config.rs`, `self_group.rs`, `patch.rs` and the hidden launcher doc
- Files: `crates/ocx_cli/src/command/config.rs`, `crates/ocx_cli/src/command/self_group.rs`, `crates/ocx_cli/src/command/patch.rs`, `crates/ocx_cli/src/command/launcher.rs`, `crates/ocx_cli/src/command.rs` (test table only).
- Red first: the same test, with rows added: (`config setup`, `` `already_adopted` ``), (`config setup`, `` `dirty` ``), (`config test`, `` `registry_default` ``), (`self setup`, `` `no_op` ``), (`self setup`, `` `completed` ``), (`self setup`, `` `shims` ``), (`self setup`, `` `outcome` ``), (`patch sync`, `` `reason` ``), (`patch why`, `` `variable` ``), (`patch why`, `` `reason` ``). Red today at the anchors in Facts.
- Change: apply the edits named in Facts for `config.rs` (:38-44, :131-132), `self_group.rs` (:112-127; also say `skipped_dirty` where it says `skipped`, and `jq .status` stays), `patch.rs` (:46, :121-127). In `launcher.rs:28` the doc comment shows `'<pkg-root>'`; the positional is `package_root` since the launcher id rename (`crates/ocx_cli/src/command/launcher/exec.rs:36`), so write `'<package-root>'` (hidden help; glossary avoid form). Do not touch the `unreadable` status sentences at `config.rs:87-90` (see Risks).
- Test: `cargo test -p ocx --lib command::tests::help_names_no_retired_report_word`
- Commit subject: `docs(cli): help for config setup, config test, self setup, patch sync and patch why names the current report keys and statuses`

### Already done in phase 1
- The contract stub: `Stability`, `as_str` and `Leaf::stability()` exist (commit bd621f34e; `crates/ocx_cli/src/command/stability.rs`). This package fills the rows; it does not create the file.
- Report-side renames behind every stale sentence above are landed in `crates/ocx_cli/src/api/data/` (clean status, `ocx_home`, `payload_digest`, `skipped_conflict`, `default_tags_written`, `candidate_counts`, `transparency_log_index`, `env_files`, the shared `unchanged` and `skipped_dirty` words).
- Help already correct for `self update`, `config update --check`, the `--check` exit 88 sentences, `index list` ranking and the self-setup failure-by-cause text (`self_group.rs`, `config.rs`, `command.rs:310-330`).
- Nothing about the gate: the ruling removed it before code was written.

### Outside the file set
- Files listed in the package but needing no change: `test/tests/test_vendor.py`, `test_vendor_parity.py`, `test_package_vendor.py`, `test_package_export.py`, `test_package_import.py` (none sets or reads `OCX_EXPERIMENTAL`; none asserts help text), and `test_experimental_gate.py` (absent, stays absent). No doc script under `test/doc_scripts` mentions the variable. No new acceptance module: the Rust tests prove the prefix; the plan's probe (`ocx vendor --help` starts with `(experimental)`) is a manual check on the built binary.
- Generated, owned by the integration step (regenerate to run checks, restore before the commit): `crates/ocx_schema/tests/golden/cli.json`, `crates/ocx_sdkgen/tests/golden/rust/commands.rs`, and the pages `website/src/content/docs/reference/command-line/{commands,config,self,patch,package-consuming,package-publishing}.md`. `crates/ocx_schema/tests/golden/reports.json` is unchanged by this package (no `api/data` rustdoc edit).
- Hand-written website pages naming the old keys (for example `guides/vendor.mdx`, `guides/move-to-config-v2.mdx`): documentation sweeps D5 and D6, phase 3.
- `crates/ocx_cli/src/command/package_cascade_repair.rs:27,54`, `package_copy.rs`, `pull.rs`, `package_prune.rs`: the family packages own them; the keyed grep found no stale word in them at this head.
- The `stability` field in `cli.json`, the generated level table and `stability.md`: CLI-JSON, D2 and D1 read `Leaf::stability()` from step 1.

### Reversed decisions
- Site `crates/ocx_cli/src/command/stability.rs:46-51` (test `every_leaf_is_stable`) and the contract note in `.claude/artifacts/plan_interface_freeze_p0.md:164` ("`Leaf::stability()` is `Stable` for every leaf"): old, a stub that labels nothing; new, 6 experimental, 3 internal, rest stable, rewritten in step 1. The p0 plan line is a closed record and stays; the test is the live pin.
- Each help sentence in step 2 and 3 is a pin of the old key at its own site; each is rewritten there.
- No other pin found in a rule file, ADR row or test for these sentences (grep of `.claude/rules`, `test/tests`, `test/lint`).

### Risks
- The ADR (`.claude/artifacts/adr_interface_freeze.md:185`) names the `launcher` family and `shell state` as internal. Decided 2026-12-13: `shell state` is internal, so there are three internal leaves (`Leaf::ShellState` at `crates/ocx_cli/src/command/leaf.rs:103`); the ADR line and the parent plan row now say three.
- The owner rulings R24 and R27 ("an unreadable successor fails by cause", in `config upgrade` and `config update`) remove the `unreadable` status from both reports and rewrite the help at `config.rs:87-90`. That work is package SUCC (CL.5), which runs after STAB-HELP step 3 in the same pipeline, so STAB-HELP leaves the `unreadable` sentences alone.
- The help rule asks for an about of about 70 characters; the six prefixed abouts are longer (the vendor about is already 82). No lint was found that reads the length (grep of `ocx_sdkgen/src` and `app.rs` guards); not proven for the website generator.
- The `(experimental)` prefix is also what the lint lane's ARGS-EVO-15 check will read in phase 3 (`.claude/skills/cli-json-reference/checks/surface_lint.py:813`): it needs the summary, not only the long text, to start with the prefix. Step 1 covers both.
- The test table matches by command path and backticked token. A token that later returns with a new meaning (for example `reason` on a new report) needs the row dropped; the table should say why each row exists.
- WS2 may change sentences that name the render directory in `clean`, `pull`, `lock` and `remove` help (`shells/default-<hash>`); not established; those are layout words, not keys, and are not in this sweep.
- The bin crate has a lib target, so the narrow commands use `--lib`; the full list of retired words is derived from the consolidated rename table plus a read of each help string; words in files outside the five named were checked by a keyed grep only.

## SUCC: An unreadable successor fails by cause in `config upgrade` and `config update`, plain and --check

### Facts
- The three listed files exist at the head. `crates/ocx_cli/src/command/config_upgrade.rs` maps the offer to a report: `check_report` (:96-117) turns `SuccessorOffer::Unreadable { reason }` into status `unreadable` (:111-114); `move_report` does the same for `UpgradeOutcome::None(Unreadable)` (:137-140); `check_exit` (:73-79) gives 88 for `WouldMove`, 82 for `Blocked`, 0 for everything else. `execute` returns `ExitCode::SUCCESS` after `move_report` (:65).
- `ConfigUpgradeStatus::Unreadable` is declared at `crates/ocx_cli/src/api/data/config_upgrade.rs:21` and printed at :38. The `reason` field doc (:62) says "blocked or unreadable". `SCHEMA_VERSION` is 1 (:68); `ConfigUpgradeReport` is not in `crates/ocx_schema/contract/baseline/reports.json` (its only `unreadable` value, :5564, is the `config update` successor status). Removing the word from this new enum is not a break against the baseline: no ledger row, no version bump, root stays 1.
- `SuccessorOffer::Unreadable { reason: String }` is declared at `crates/ocx_package_manager/src/tasks/config_chain.rs:220`. The enum derives `Clone, PartialEq, Eq` (:201). It is produced at two sites only:
  - `offer_from` (:930-935): when no candidate was offered or blocked, `reason` is the `skipped` strings joined by "; ". Each skipped entry is built at :899 (a candidate that is not a `config.v2` document, `DocumentError::ArtifactUnexpected`, exit 65), :903 (any `fetch_graph_seeded` error, typed `crate::Error`), :915 (`offer_load_refusal`, a `DocumentError`), :927 (a `verify_graph` error), and :887 (the 64-document budget message, which has no error). Every typed error is rendered with `ocx_util::error::render_chain` and dropped, so the reason string hides the typed error today.
  - `refresh_locked_to` (:686-692): an `offer_from` error after a committed refresh becomes `Unreadable { reason: render_chain(&error) }`.
- Causes the offer can carry, with the code the owning type declares (`DocumentError` at config_chain.rs:41-81): `document_artifact_unexpected` 65; `document_not_found` 79 (`NotFound`); a mirror refusal by delegation; `RequiresNewerOcx` 82 (never skipped, blocked is handled apart); registry failures through `crate::Error::OciClient` (69, 75, 80, 79 by their own classification); signature and trust failures from `verify_graph` (the `document_signature_required` family, exit 81 per ADR section 9.7; whether an unsigned candidate hits exactly that variant is not established). The ruling lists 69, 75, 79, 80 and 65; the verification case may add 81. Which of several skipped candidates names the code: not decided by the ruling (see Risks).
- Blocked wins over unreadable: `offer_from` returns `Blocked` when any candidate was blocked (:930-931), and `upgrade` returns `UpgradeOutcome::Blocked` for it (:373-375), which `move_report` turns into the 82 error via `blocked_error` (config_upgrade.rs:144-148). That path stays.
- Readers of `SuccessorOffer::Unreadable` outside the package: `crates/ocx_cli/src/command/config_upgrade.rs` (above); `crates/ocx_cli/src/command/config_update.rs:455` (`successor_out`, status `unreadable` in the `config update` report; R27 turns it into an error and removes the status, and `execute_check` at `:292-312` builds the same value through `successor_out`); `crates/ocx_cli/src/api/data/config_update.rs:199` (`successor_notice`, ignores it) and its test at :283 (constructs one); `crates/ocx_package_manager/src/tasks/managed_config.rs:101` (`tick_chain`, notify posture: `Ok(Offered)` is drift, everything else is `UpToDate`, so an unreadable offer keeps throttling); `crates/ocx_cli/src/app/managed_config_check.rs:82` (`offered_successor`, notice only). The tick's apply branch (managed_config.rs:62-85) never reads `Unreadable`: it matches `refresh_chain` errors (`ManagedConfigFetch` is `UpToDate`). The tick keeps its behaviour, as the carry-over decides; no edit there. CL.4 adds a pin test over `tick_chain` that is green today and must stay green: the conversion into an error happens in the two commands, never in the offer.
- `contract.rs` already declares `ConfigUpgrade` as `[report, report_then_fail]` (crates/ocx_cli/src/command/contract.rs:157-158); an error document needs no new declaration. Not read in full: how the contract test treats an error-only exit for a `report` command (not established; the CLI step's acceptance run shows it).
- Help text that says `unreadable` with exit 0: `crates/ocx_cli/src/command/config.rs:87-90` (the `Upgrade` long_about) and the `--check` flag help at config_upgrade.rs:19-22 ("else 0"). Generated reference at `website/src/content/docs/reference/command-line/config.md:156,158` follows the help.
- Records that pin the old behaviour: `.claude/artifacts/adr_interface_freeze.md:323` (the sentence "The status `unreadable` remains only when the root was read and no successor it names could be read or verified, which the plain run also reports at exit 0"); `.claude/artifacts/plan_interface_freeze_p1.md:210` (R18 detail, same sentence); `.claude/artifacts/adr_patch_config_v2.md` lines 669, 685, 1006 (status list), 1454 (`document_not_found` row: "a successor candidate the registry does not serve is `unreadable`, exit 0"), 1463 ("outcomes `none`, `unreadable` and `not_moved` are report statuses with exit 0") and 2289 (an amendment row that says the same). The SUCC row of `plan_interface_freeze.md` was added in the plan-fix pass of 2026-12-13.

### Step 1: Carry the typed cause of an unreadable successor out of the offer
- Files: `crates/ocx_package_manager/src/tasks/config_chain.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/command/config_upgrade.rs` (pattern sites only, so the workspace builds)
- Red first: `crates/ocx_package_manager/src/tasks/config_chain.rs` tests::`an_unreadable_successor_carries_the_cause_of_its_first_failed_candidate`: seed a root naming `example.com/gone:1` (absent), call `manager.check_chain()`, destructure `Some(SuccessorOffer::Unreadable { cause, .. })` and assert `ocx_exit::ClassifyExitCode::classify(&*cause)` is `Some(ocx_exit::ExitCode::NotFound)`; a second case with a legacy-package candidate (existing helper `succ_seed_legacy`) asserts `DataError`. Red today because `Unreadable` has no `cause` field (compile error).
- Change:
  1. Add a field to `SuccessorOffer::Unreadable` (config_chain.rs:220) holding the first typed failure. `crate::Error` is not `Clone`, and the enum derives `Clone, PartialEq, Eq`, so wrap it in a small private-constructor newtype around `Arc<crate::Error>` with `Clone`, `Debug`, `PartialEq`/`Eq` by `Arc::ptr_eq`, `Display` delegating to the inner error, and `std::error::Error` whose `source()` returns the inner error, so a chain walk reaches `crate::Error` and its declared code. Keep `reason` as is: `config update` still prints it.
  2. In `offer_from` keep `skipped: Vec<String>` for the reason and add a `first_failure: Option<crate::Error>` set at :899 (build `DocumentError::ArtifactUnexpected` for the "not a config.v2 document" case), :903, :915 (`crate::Error::from(error)`) and :927, in candidate order. The budget entry at :887 sets none.
  3. At :686-692 build the offer from the `offer_from` error itself.
  4. Update the pattern sites to `{ reason, .. }`: config_upgrade.rs:111 and :137, config_update.rs:455, api/data/config_update.rs test :283. Update the existing in-module tests that match `Unreadable { ref reason }` or `{ .. }` only if they stop compiling (config_chain.rs:2251, :2285, :2634, :2682, :2898, :2907, :3112).
- Test: `cargo test -p ocx_package_manager config_chain`
- Commit subject: `refactor(config): an unreadable successor offer carries the typed cause of its first failed candidate`

### Step 2: Fail `config upgrade` by cause when no named successor can be read
- Files: `crates/ocx_cli/src/command/config_upgrade.rs`, `crates/ocx_cli/src/api/data/config_upgrade.rs`, `crates/ocx_cli/src/command/config.rs`
- Red first: `crates/ocx_cli/src/command/config_upgrade.rs` tests::`an_unreadable_successor_fails_by_cause_in_both_modes`: build `SuccessorOffer::Unreadable` with a cause of `DocumentError::NotFound` (79) and assert `check_report(...)` and `move_report(UpgradeOutcome::None(that), ...)` both return `Err`, and `crate::exit::classify_error(&err)` equals `ocx_exit::ExitCode::NotFound`; repeat with a transient registry cause (75). Red today: both return `Ok` with status `unreadable` (the matrix test `upgrade_report_status_matrix` at :211-212 and :258-266 pins this and must be rewritten with it).
- Change:
  1. `check_report` (:96) returns `anyhow::Result<ConfigUpgradeReport>`; the `Unreadable` arm returns `Err(anyhow::Error::new(cause))`. `execute` (:44-48) propagates with `?` before `context.api().report`, so stdout holds the error document, no report.
  2. `move_report` (:137-140): the `UpgradeOutcome::None(Unreadable)` arm returns the same error.
  3. Delete `ConfigUpgradeStatus::Unreadable` and its `Display` row (api/data/config_upgrade.rs:21, :38); change the `reason` doc at :62 to "Why the status is `blocked`".
  4. `check_exit` loses the `Unreadable` mention in its comment (:71-72); rewrite the unit test `check_exits_88_for_a_move_82_for_a_blocked_successor_and_0_otherwise` (:219) without `S::Unreadable`.
  5. Help: rewrite config.rs:87-90 and the `--check` doc (config_upgrade.rs:19-22) so they list the statuses without `unreadable` and say that a successor that cannot be read or verified fails with the exit code of the cause (69, 75, 79, 80 or 65) and an error document, in both modes; keep ASCII and no record references (quality-cli-help rule).
- Test: `cargo test -p ocx config_upgrade` (package `ocx`; also `cargo test -p ocx app::tests::cli_help_text` for the help guards)
- Commit subject: `fix(config): config upgrade fails with the exit code of the cause when no named successor can be read`

### Step 3: Move the acceptance cases, the guide and the records to the new rule
- Files: `test/tests/test_config_upgrade.py`, `test/tests/test_config_v2_signing.py`, `website/src/content/docs/guides/move-to-config-v2.mdx`, `.claude/artifacts/adr_interface_freeze.md`, `.claude/artifacts/plan_interface_freeze_p1.md`, `.claude/artifacts/adr_patch_config_v2.md`, `.claude/artifacts/plan_interface_freeze.md`
- Red first: `test/tests/test_config_upgrade.py::test_upgrade_check_unreachable_successor_fails_with_the_cause_like_the_plain_run` (renamed from :255): seed a legacy line whose successor is `localhost:1/down/next:1`; assert `config upgrade --check` and plain `config upgrade` each exit 75 (expected from the existing root assertion at :270-272; confirm on the run) with `error.detail` equal on both and no `status` key on stdout. Red today: both exit 0 with status `unreadable` (:263-268). Also `test_config_v2_signing.py::test_legacy_payload_policy_refuses_unsigned_successor` (:810-835): assert the exit code and detail of the signature refusal (expected 81 `document_signature_required`, to confirm) instead of `report["status"] == "unreadable"` at :830.
- Change:
  1. Rewrite the two cases above; keep the root-unreachable assertion and `test_upgrade_fails_with_the_cause_of_an_unreadable_legacy_root_payload` (:275) as they are, retitling its docstring if it still says "no `unreadable` status".
  2. Guide: `move-to-config-v2.mdx:127` (the status table row of the `config update` successor object loses `unreadable` too (R27); add one sentence: while a named successor cannot be read, `config update` fails) and the exit table row at :142 becomes "Legacy seed, successors named, none readable: the exit code of the cause, for example 75, with an error document, in both columns".
  3. `adr_interface_freeze.md:323`: replace the sentence about `unreadable` remaining with the owner ruling of 2026-12-13 (an unreadable successor fails by cause in `config upgrade` and `config update`, plain and `--check`; `unreadable` leaves both reports); also say in the check rule paragraph (:321) that the successor failure is a check that could not be made. The ruling paragraph of R24 to R27 already stands in the ADR (added in the plan-fix pass of 2026-12-13). `plan_interface_freeze_p1.md:210`: same sentence. `adr_patch_config_v2.md`: the rows listed in Facts, each stating the new reading.
  4. `plan_interface_freeze.md`: add the SUCC row to section 6 P2 and a note under section 2.
- Test: `cd test && uv run pytest tests/test_config_upgrade.py tests/test_config_v2_signing.py -k "unreadable or unsigned_successor or unreachable_successor" -v` (after refreshing `test/bin/ocx` with `task test:quick` build step; direct pytest runs the stale binary). Website part: `cd website && ocx exec pnpm node -- pnpm exec astro check` is not needed; run `task website:build` once if the worker has time.
- Commit subject: `test: config upgrade acceptance cases and the move guide state that an unreadable successor fails by cause` (the plan and ADR edits in a second commit `chore: record the SUCC ruling in the freeze ADR and plans` if the worker splits)

### Already done in phase 1
- `config upgrade --check` and the plain upgrade read a damaged or newer stored pointer as no pointer; a legacy root whose payload cannot be fetched or read already fails by cause with one error on `config upgrade`, `--check` and `config update` (plan_interface_freeze_p1.md:210; test `test_upgrade_fails_with_the_cause_of_an_unreadable_legacy_root_payload`, test_config_upgrade.py:275).
- `--check` exit 88 for `would_move` and 82 for `blocked` (config_upgrade.rs:73-79); `ConfigUpgrade` declared `report_then_fail` (contract.rs:157-158); errors document at version 2 with `error.retryable`.
- The background tick keeping its throttle on an unreadable legacy root: test `the_tick_on_a_legacy_root_whose_payload_cannot_be_read_throttles` (config_chain.rs:3037) and `tick_chain` (managed_config.rs:62-85). Nothing to do.

### Outside the file set
- `crates/ocx_package_manager/src/tasks/managed_config.rs`, `crates/ocx_cli/src/app/managed_config_check.rs`: read the offer but need no change; the tick stays as is.
- Generated, altered by this change, regenerated once by integration (workers regenerate locally only to run checks and restore them): `crates/ocx_schema/tests/golden/reports.json` (the `ConfigUpgradeStatus` enum loses `unreadable`; which of the three `unreadable` lines :1476, :1714, :7059 belongs to it is not established), `crates/ocx_schema/tests/golden/cli.json` (help text), `crates/ocx_sdkgen/tests/golden/rust/types.rs` (`ConfigUpgradeStatus`, one of :2248, :3183, :12654), `website/src/content/docs/reference/command-line/config.md`. `crates/ocx_schema/contract/ledger.toml` needs no row for `config upgrade` (new root, no baseline), but the released `unreadable` value of the `config update` successor object needs one (baseline `reports.json`; the `config update` root is at baseline + 1 already), which INT-2 pastes from the gate. `detail_rows.txt` unchanged unless a new slug appears (none planned).
- `test/tests/test_compat_v06_config.py`, `test_compat_v06_patches.py`: call `config upgrade`; no `unreadable` assertion found by grep; not otherwise read.

### Reversed decisions
- `adr_interface_freeze.md:323` and `plan_interface_freeze_p1.md:210`: "`unreadable` remains ... which the plain run also reports at exit 0" becomes "`config upgrade` and `config update`, plain and `--check`, fail by cause; `unreadable` leaves both reports".
- `adr_patch_config_v2.md` lines 669, 685, 1006, 1454, 1463, 2289: `unreadable`, exit 0 for `config upgrade` becomes a failure with the cause's code; line 1454 `document_not_found` now also covers a successor candidate the registry does not serve (exit 79).
- `crates/ocx_cli/src/command/config_upgrade.rs:71-72` comment ("every other status is a state the plain upgrade reports without failing") and the unit tests at :199-212, :258-266, :219-228; `config.rs:87-90` help; `reference/command-line/config.md:156,158` (generated); guide `move-to-config-v2.mdx:127,142`; config_chain.rs tests at :2898-2925 (`upgrade_state_matrix` row `LegacyUnreadable` stays at the package level since the offer still reports it).

### Risks
- Several candidates can fail with different codes (for example a down registry first, an absent tag second). The ruling does not say which names the exit code. The brief proposes the first failed candidate in list order (the admin lists the newest line first, so it is the one the move would take); owner confirmation not obtained.
- A budget-only skip (:887) carries no typed error; reachable only after earlier candidates produced one, so the fallback is unreachable by reading, but not proven. The worker should return a `DataError` document-level error there rather than panic.
- `Arc<crate::Error>` newtype plus `source()` chaining must make the CLI classifier reach the cause: `classify_error` walks `chain()` and downcasts known types (exit.rs:182). The step 2 red test asserts exactly this; if the newtype itself needs a registry row, that is the one place the design can fail.
- `config update` fails by cause as well (R27): `SuccessorStatus::Unreadable` (`api/data/config_update.rs:94`) is removed. Not established: whether `refresh_chain` has already published the new chain state when a successor then fails; CL.5 reads it and records the answer.
- Changing the exit is a break a released 0.6.x reader cannot observe (`ConfigUpgradeReport` is new in 0.7), so the step 2 subject carries no `!`.
- Acceptance runs use `test/bin/ocx`; a stale copy makes step 3 red or green for the wrong reason. Refresh before running.

## CLI-JSON: cli.json gains value_name, aliases, stability, deprecated, removed and config_key

### Facts
- All three listed files exist at 7508900e3: `crates/ocx_schema/src/cli.rs` (1718 lines, tests from line 1027), `crates/ocx_cli/src/app/config_keys.rs` (empty stub), `test/lint/test_deprecated_spellings.py` (772 lines). Every one of them changes. No file on the list is a no-op.
- `cli.json` today has top-level keys `schema_version`, `root`, `env`, `retired` only (`crates/ocx_schema/src/cli.rs:31-37`, golden `crates/ocx_schema/tests/golden/cli.json`). `schema_version` stays 1: the gate never reads it and `crates/ocx_schema/tests/schema_outputs.rs:649` pins 1. Do not bump.
- Structs to extend: `CommandSpec` (cli.rs:40-56), `ArgSpec` (59-102), `EnvSpec` (155-178), `Cli` (31-37), `Sources` (200-206, built by `Sources::ocx()` at 209-217). `Sources` is built only in cli.rs; its tests use the `..no_sources()` update form (cli.rs:1033-1040), so only `no_sources()` needs the new fields.
- Command `deprecated` is hard-coded `None` at cli.rs:311 and arg `deprecated` at cli.rs:372, with a comment at cli.rs:309-310 saying the tables are "not read here yet". `ocx::command::deprecated::FLAGS` (`crates/ocx_cli/src/command/deprecated.rs:99`) holds the two login rows (`LOGIN_VERIFY`, `LOGIN_NO_VERIFY`, lines 91-96) and `REMOVAL` is 1.0.0 (line 15). `RenamedCommand` was dropped, so no command ever gets `deprecated`; leave the field and its `None`.
- The hidden login args already exist in the golden (`deprecated_verify`, `deprecated_no-verify`, hidden, with `overrides`), so the join has real rows to find. The old join to restore is in `git show a801397cf^:crates/ocx_schema/src/cli.rs` (`fn deprecation`, lines 411-424 of that file; old `Sources` fields lines 206-208). It matched on `row.path.path().join(" ") == path && row.old.is_spelled(long, short)`; `Spelling::is_spelled` still exists (deprecated.rs:34). The old `removal` was a minor form (`"0.7"`); now use `deprecated::REMOVAL.to_string()` (`"1.0.0"`). The compat differ's `removable()` (`crates/ocx_sdkgen/src/compat.rs:711-717`) parses full releases, so `"1.0.0"` is fine and not yet reached by 0.7.0.
- `removed` source: `ocx::command::removed::REMOVED` holds the 12 tombstones (`crates/ocx_cli/src/command/removed.rs:30-48`): `run`, `package describe`, `package info`, `-c` on `config push`, `package copy`, `package push`, `-l` on `package create`, `--tags`, `--description`, two `--out`, and `--package`. Types `Tombstone { spelling, release, replacement }` and `Removed::{Command{parent,name}, Flag{path,old}}` are public (removed.rs:14-27). `replacement` is stored with quotes for commands (`'exec'`) and bare for flags (`--cascade`, `the <PACKAGE> positional`).
- `stability` source: `Leaf::stability()` (`crates/ocx_cli/src/command/stability.rs:25-28`) is a stub returning `Stable` for every leaf; `Stability::as_str` exists (line 17). STAB-HELP fills the rows (6 experimental, 3 internal). `Leaf::ALL` and `Leaf::path()` are public (`crates/ocx_cli/src/command/leaf.rs:25,113`), and `ocx_schema` already depends on the `ocx` crate, so no new crate edge. `OCX_EXPERIMENTAL` and `stability::gate` do not exist and must not be added (plan section 2: no runtime opt-in).
- Derivation rules (design text, package note): command = `Leaf::stability()` for a leaf, else `internal` when hidden, else `stable`; arg = `internal` when `hidden` and it has no `deprecated`, else `stable`; env = `internal` for `Visibility::Plumbing`, else `stable`. The golden has 1 hidden command (`launcher`), 10 hidden args (3 of them the deprecated login ones), 4 plumbing env entries, 93 foreign and 57 public.
- Aliases: exactly four visible aliases exist: `remove` as `rm` (`crates/ocx_cli/src/command.rs:398`), `exec` as `x` (command.rs:425), `index list` as `ls` (`crates/ocx_cli/src/command/index.rs:31`), `package exec` as `x` (`crates/ocx_cli/src/command/package.rs:498`). No hidden alias exists.
- `value_name`: clap returns `None` from `Arg::get_value_names()` when none was set (clap_builder 4.6.7 `arg.rs:4334`), and help then renders the id. The docs generator falls back to the upper-cased id (`crates/ocx_schema/src/docs/read.rs:159-161`). The golden has 297 non-switch, non-count args; all need a value name (design: 235 of 401 lint findings came from the missing one).
- `config_key`: the config key registry the docs read is `crate::docs::read_model().config_keys` (`crates/ocx_schema/src/docs.rs:203`, keys are dotted, e.g. `blobs.cache_dir`). Flags that bind a key, found from the doc comments of `ocx_config` and `website/src/content/docs/reference/configuration.md`: `--blob-dir` to `blobs.dirs`, `--blob-cache-dir` to `blobs.cache_dir` (root flags; `crates/ocx_config/src/blobs.rs:21-28`), `--records-dir` to `records.dir`, `--records-name` to `records.name` (`crates/ocx_cli/src/options/records.rs:15,27`; on `exec` and `package exec`), `--hook`/`--no-hook` to `shell.hook` and `--completion`/`--no-completion` to `shell.completions` (`self setup` and `self activate`; `crates/ocx_config/src/shell.rs:44,51`), `--no-modify-path` to `shell.modify_path` (`crates/ocx_cli/src/options/modify_path.rs:18`). Other bindings: not established beyond that grep.
- Freed letters: `-c` was `--cascade` and `-l` was `--compression-level` (both tombstones). `--config` and `--log-level` keep the shorts and are root-only on purpose (`crates/ocx_cli/src/app/context_options.rs:21-22`). The restored test must fail if either becomes `global = true`.
- The compat gate reads additive fields generically: `compat.rs:729-731` counts top-level keys other than `root`, `env`, `retired`, so a new `removed` array is counted and the keyword check at `crates/ocx_sdkgen/tests/compat_gate.rs:538` (differ count equals plain key walk) stays equal. No G code reads `stability`, `aliases`, `value_name`, `config_key` or `removed`; `deprecated` is read only for removal (`compat.rs:711`) and command hiding (`compat.rs:756`). The SDK reader (`crates/ocx_sdkgen/src/ir.rs:673-780`) ignores unknown keys and already skips hidden and deprecated args, so the SDK golden should not change (not run).
- Measured lint effect (ran the sweep helpers with injected rows, no pytest): with the 12 removed rows added, the only repo hits are 11 lines in `test/tests/test_exit_codes.py` (lines 84-104, one per multi-word spelling); `run` has none. With the two login rows added, `test/tests/test_login_deprecated_probe.py` yields zero hits, because it builds its argv through the `_login` helper (lines 45-91). So the existing positive control in `test_no_deprecated_spelling_survives_outside_its_own_deprecation_test` (test_deprecated_spellings.py:263-275) turns red the moment the golden publishes the login rows.

### Step 1: Publish the login deprecation window, value names and command aliases
- Files: `crates/ocx_schema/src/cli.rs`
- Red first: `crates/ocx_schema/src/cli.rs` tests, `every_renamed_flag_exports_its_window` (restored from `a801397cf^`, adapted to the two login rows, `FLAGS.len() == 2`): for `login --verify` and `login --no-verify` the exported arg is hidden and `deprecated.replacement == "login --probe"` / `"login --no-probe"` with `removal == "1.0.0"`, and a visible `probe` / `no_probe` arg exists. Red today: the `deprecated` field is `None` (assertion "exports no window"). It compiles today. Second test, `every_value_taking_argument_exports_a_value_name`: every arg whose value is not `Switch` or `Count` has a non-empty `value_name`, switches and counts have none. Red today by compile error (no field); add the field as `None` first to see the assertion fail. Third, `visible_aliases_reach_the_export`: `remove` lists `rm`, `exec` lists `x`, `index list` lists `ls`, `package exec` lists `x`, a command without alias has an empty list.
- Change:
  1. `Sources` (cli.rs:200-206) gains `renamed_flags: &'a [RenamedFlag]`; `Sources::ocx()` (209-217) sets it to `ocx::command::deprecated::FLAGS`; `no_sources()` (1033) sets `&[]`.
  2. Restore `fn deprecation(arg, path, sources)` and call it at cli.rs:372 instead of `None`; the replacement text is `"{path} {new}"` (for example `login --probe`), the removal is `deprecated::REMOVAL.to_string()`. Rewrite the comment at cli.rs:309-311; the command-level `deprecated` stays `None` with a comment that no command row exists.
  3. `ArgSpec` gains `value_name: Option<String>` after `value`: `arg.get_value_names().and_then(first)` else the upper-cased id, `None` for `Switch` and `Count` (compute from `value_spec`). Doc comments must carry no intra-doc links (test at cli.rs:1598).
  4. `CommandSpec` gains `aliases: Vec<String>` (`#[serde(skip_serializing_if = "Vec::is_empty")]`) from `command.get_visible_aliases()`.
  5. Restore the helper tests the old file had (`flag_rows`, `spelled`) in reduced form for the two login rows.
- Test: `cargo test -p ocx_schema --lib cli::`
- Commit subject: `feat(cli): cli.json publishes the login deprecation window, every value name and the command aliases`

### Step 2: Publish stability levels, flag config keys and the removed spellings
- Files: `crates/ocx_schema/src/cli.rs`, `crates/ocx_cli/src/app/config_keys.rs`
- Red first: `crates/ocx_schema/src/cli.rs` tests. (a) `stability_follows_the_leaf_table_then_hidden`: with an injected `Sources` table `[(["x"], "experimental")]` the command `x` exports `experimental`, a hidden group exports `internal`, any other `stable`; a hidden arg without `deprecated` is `internal`, a hidden deprecated arg is `stable`; the live export marks `launcher exec`, `launcher shim` internal and `vendor`, `export`, `import`, `package vendor`, `package export`, `package import` experimental (this last part is red until STAB-HELP has landed its rows; red today as the stub says `stable`). (b) `removed_rows_reach_the_export`: `cli.removed.len() == REMOVED.len()`, the `config push` row reads `path ["config","push"]`, `spelling "-c"`, `release "0.7.0"`, `replacement "--cascade"`, the `run` row reads `path []`, `spelling "run"`. Joining `path` and `spelling` gives the old spelling as a sweep needs it. Red today: no `removed` field. (c) `a_freed_short_letter_is_not_rebound`: for every removed row whose spelling is one letter, no arg of the command at that path and no `global` arg of the root or an ancestor carries that short; assert at least 4 such rows (`-c` three times, `-l` once) so a reader that stopped reds. Show it red by temporarily setting `global = true` on `--config` at `crates/ocx_cli/src/app/context_options.rs:22` and restoring it. (d) `every_config_key_names_a_documented_key_and_a_live_flag`: each `CONFIG_KEYS` row's key is in `crate::docs::read_model().config_keys`, its flag matches at least one exported arg, and that arg's `config_key` equals the key. Red today: the table is empty and the old test `no_flag_binds_a_config_key_yet` pins it empty.
- Change:
  1. `ArgSpec`, `CommandSpec` and `EnvSpec` gain `stability: String` (always emitted). `Sources` gains `stability: Vec<(&'a [&'a str], &'a str)>`, built in `Sources::ocx()` from `Leaf::ALL` as `(leaf.path(), leaf.stability().as_str())`.
  2. `ArgSpec` gains `config_key: Option<String>` (skip when none); `Sources` gains `config_keys: &'a [(&'a str, &'a str)]` set to `ocx::app::config_keys::CONFIG_KEYS`; the join matches the flag by long name (`--{long}`).
  3. Fill `CONFIG_KEYS` with the ten rows from Facts, and rewrite its module doc ("Empty until...") and the test `no_flag_binds_a_config_key_yet` (`crates/ocx_cli/src/app/config_keys.rs:6-16`).
  4. `Cli` gains `removed: Vec<RemovedSpec>` after `retired`, with `RemovedSpec { path: Vec<String>, spelling: String, release: String, replacement: String }`; `Sources` gains `removed: &'a [Tombstone]` set to `ocx::command::removed::REMOVED`. For a `Removed::Command` row `path` is the parent words and `spelling` the name; for a `Removed::Flag` row `path` is `leaf.path()` and `spelling` is the flag as typed (`-c`, `--tags`). `replacement` is the stored text verbatim.
  5. Env stability in `env_spec` (cli.rs:489): `Plumbing` internal, else stable.
- Test: `cargo test -p ocx_schema --lib cli::`. To check the golden shape, regenerate locally (`cargo run -p ocx_schema -- cli` and `-- cli-schema`), run `python3` over the result (every non-switch arg has `value_name`; 12 `removed` rows; 4 aliases), then restore both golden files before the commit.
- Commit subject: `feat(cli): cli.json publishes stability levels, config keys of flags and the removed spellings`

### Step 3: The deprecated-spelling sweep reads the removed rows
- Files: `test/lint/test_deprecated_spellings.py`, `test/tests/test_login_deprecated_probe.py`
- Red first: `test/lint/test_deprecated_spellings.py::test_the_removed_rows_are_swept_and_each_has_a_control` (new): `renamed_spellings()` contains `package describe`, `config push -c`, `package announce --package` and `run`; `_published_cli()["removed"]` is non-empty. Red today because the committed golden has no `removed` key and the reader ignores it. Show red against the committed golden before regenerating it locally. Also red once the golden carries the login rows: `test_no_deprecated_spelling_survives_outside_its_own_deprecation_test` fails its positive control for `login --verify` and `login --no-verify` (zero hits in the probe module).
- Change:
  1. `_published_cli()` (line 79-88) asserts the `removed` key exists and is non-empty (rows are permanent, so empty means the reader lost them).
  2. `renamed_spellings()` (line 105-145) also returns each removed row as `(" ".join([*path, spelling]), replacement)`; walk-floor asserts stay.
  3. `SOLE_ALLOWED_HIT` (line 66-71) gains the 11 multi-word removed spellings, each pointing at `test/tests/test_exit_codes.py`: `package describe`, `package info`, `config push -c`, `package copy -c`, `package push -c`, `package create -l`, `index catalog --tags`, `package copy --description`, `package announce --out`, `package claim --out`, `package announce --package`. No entry for `run`: a one-word spelling has no argv rendering, so a control would fail.
  4. `test/tests/test_login_deprecated_probe.py` gains one rendered argv line per old login spelling (for example a module constant holding `["login", "--verify"]` and `["login", "--no-verify"]` and used by the existing cases), so the control finds both.
  5. Rewrite the module docstring (lines 1-14), the `SOLE_ALLOWED_HIT` docstring (72-80) and the docstring of `test_the_login_probe_spellings_are_found_as_authored_text` (about line 607): they say the published rows "only exist once cli.json carries deprecated" and speak only of renamed spellings.
- Test: `cd test && uv run pytest lint/test_deprecated_spellings.py tests/test_login_deprecated_probe.py -v` (needs the golden regenerated locally; restore it before the commit)
- Commit subject: `test: the deprecated-spelling sweep reads the removed spellings of cli.json`

### Already done in phase 1
- `removed.rs` is filled with the 12 tombstones, `find()` and the rendering helpers (`crates/ocx_cli/src/command/removed.rs:30-148`), wired before clap and plugin lookup (`crates/ocx_cli/src/app.rs:103`). The acceptance case that pins them is `test/tests/test_exit_codes.py:78-142`.
- `deprecated.rs` is restored with `Spelling`, `RenamedFlag`, `REMOVAL = 1.0.0`, the two login rows and `warn_used` (`app.rs:131`); `login` has the visible probe flags and the hidden old ones (golden shows them).
- `stability.rs` exists with `Stability`, `as_str` and the all-stable stub; `config_keys.rs` exists as an empty stub and is declared `pub mod` at `crates/ocx_cli/src/app.rs:19`.
- Root flags `--format`, `--json`, `--offline`, `--remote`, `--frozen`, `--quiet` and `--color` are already `global`; `--config` and `--log-level` stay root-only (`context_options.rs:21-22`).
- Not needed any more: no `OCX_EXPERIMENTAL`, no `stability::gate`, no `RenamedCommand` rows.

### Outside the file set
- Generated, owned by the integration step: `crates/ocx_schema/tests/golden/cli.json` and `crates/ocx_schema/tests/golden/cli-schema.json`. No ledger row: every change is additive and no gate code reads a new field. `crates/ocx_schema/contract/ledger.toml`, the SDK golden, `exit/detail_rows.txt` and the reference pages do not change (not run to confirm).
- `test/tests/test_exit_codes.py` stays untouched; it is the positive control for 11 removed spellings.
- `test/tests/test_login_deprecated_probe.py` is the one extra file; its owner was the phase 1 login package, so this package takes the single-line edit.
- Rule and policy text that describes these fields (`.claude/rules/subsystem-cli-commands.md:233`, `.claude/rules/subsystem-interface-contract.md`, `AGENTS.md:25`) belongs to D7 and D8. Line 233 still names `RenamedCommand`, which no longer exists.
- `crates/ocx_cli/src/app/env_flags.rs` (in the design's file list) needs no change.

### Reversed decisions
- `crates/ocx_schema/src/cli.rs:309-311`: "`cli.json` publishes no deprecation until a window fills a row". New: the arg join publishes the login window; commands still never carry `deprecated`.
- `crates/ocx_cli/src/app/config_keys.rs:6-16`: "Empty until a flag binds a config key" and test `no_flag_binds_a_config_key_yet`. New: ten rows and a test that each key is a documented key.
- `test/lint/test_deprecated_spellings.py:1-14, 72-80, ~607`: "a row cli.json publishes arms the sweep itself", "until then" control wording. New: rows are published, the sweep also reads `removed`, and each removed spelling has a control.

### Risks
- STAB-HELP must land first for the live half of the stability test; until then the leaf rows are the all-stable stub. `Leaf::stability()` is const fn with `let _ = self`, so the join must call it, not the table.
- `shell state` is internal (decided 2026-12-13). Test (a) asserts the three internal leaves and the six experimental leaves.
- `value_name` falls back to the upper-cased id (for example `PACKAGES`) when the arg declares none; the later lint lane may prefer explicit names. Not established.
- The `replacement` of a `removed` row is published without quotes (decided 2026-12-13): the export strips the quotes of the tombstone text, and CL.8 asserts it.
- The new golden is regenerated only at integration, so until then `golden_schemas` and the lint module are red on this branch by design (plan section 7).
- The compat gate was not run: that `deprecated` on the two login args and the new fields raise no G code is read from `compat.rs`, not measured.
- `--hook` and `--completion` exist on both `self setup` and `self activate`; the join by long name labels both. Whether `self activate` truly binds `shell.hook` is read from the key's doc comment only.
- The Python sweep was simulated by importing the module with stubs, not run under pytest; the hit counts above come from that simulation.

## D2: Generator: stability index entry, CommandEntry.stability, intro text fixes

### Facts
- All three listed files exist: `crates/ocx_schema/src/docs.rs` (model structs), `crates/ocx_schema/src/docs/render.rs` (1469 lines), `crates/ocx_schema/tests/docs.rs` (646 lines). `crates/ocx_schema/src/docs/read.rs` (533 lines) is not on the list but must change (see Step 2). Its last phase 0 edit is not a conflict: no other phase 2 package is known to touch it.
- Stale line numbers: the list says `render.rs:341`, `:661`, `:1213`. At the head they are `render.rs:340` (index intro, `"Options before the command name apply to every command. Each command group has its own page."`), `render.rs:661` (`TRUTHY_VALUES`), and `render.rs:1206` (exit-codes intro inside `exit_page`, text `Values are stable across releases, so branching on `$?` is supported.`). `render.rs:1213` is `SYSEXITS_MAX`.
- The stability source exists as a stub. `crates/ocx_cli/src/command/stability.rs:7-31` has `pub enum Stability { Stable, Experimental, Internal }` with `as_str()` (`"stable"`, `"experimental"`, `"internal"`) and `Leaf::stability()`, which returns `Stable` for every leaf. The test `every_leaf_is_stable` (`stability.rs:~45`) pins that. STAB-HELP fills the rows (6 experimental leaves: `vendor`, `export`, `import`, `package vendor`, `package export`, `package import`; plus the internal ones) and adds the `(experimental)` help prefix. Until then the generator has nothing non-stable to show.
- `Leaf::ALL` and `Leaf::path()` are public (`crates/ocx_cli/src/command/leaf.rs:~20` and `:~100`, `pub mod leaf;` at `command.rs:44`, `pub mod stability;` at `command.rs:92`). `ocx_schema` already links `ocx` (`crates/ocx_schema/Cargo.toml`, `crates/ocx_schema/src/cli.rs:16` imports `ocx::command::contract`). So `read.rs` can join by path with `ocx::command::leaf::Leaf::ALL` and `ocx::command::stability`, with no change to `cli.rs` or to cli.json. The join is by `Leaf::path()` against `CommandEntry.path`.
- A command group (`package`, `config`, `index`, ...) is not a `Leaf`, so a group entry gets `stable`. Hidden commands never reach the model: `walk` skips them (`read.rs:~66-70`, `!sub.is_hide_set()`), and the `launcher` family is `#[command(hide = true)]` (`crates/ocx_cli/src/command/launcher.rs:23`). `shell state` has no `hide` (`command/shell.rs:215`), so if STAB-HELP marks it internal it shows in the table. Count of rows is therefore derived from the model, never written as a literal.
- `CommandEntry` is at `docs.rs:64-77` and derives `Default`. `Stability` does not derive `Default`, so the new field is `pub stability: String` holding `as_str()`, like `EnvVarEntry.visibility: String` (`docs.rs:~95`). This differs from the design stub (`stability: Stability`) and avoids editing `stability.rs`, which STAB-HELP owns.
- The index page builds `index_entries` in `render.rs:~251-335`: global flag entries (15 today), `## Command pages {#command-pages}` (`render.rs:~317`), `## Anchors on other pages {#moved-anchors}` (`render.rs:~335`). The committed `website/src/content/docs/reference/command-line/index.md` has 17 `##` headings. The cap `MAX_ENTRIES_PER_PAGE = 20` (`docs.rs:17`) is enforced only for command group pages (`render.rs::split`, `:413`), not for the index page. So the "17 of 20" figure is not enforced anywhere; the new test must assert it.
- `command_entry` (`render.rs:532-573`) prints `prose(&sentence(&command.summary))`, so an `(experimental)` prefix in the clap `about` reaches the page with no render change. `split_help` (`read.rs:167`) keeps the first line as the summary.
- C1 (root flags after the subcommand) is done: `--format`, `--json` (`crates/ocx_console/src/options/format.rs:15,21`), `--offline`, `--remote`, `--frozen`, `--quiet`, `--color` carry `global = true` (`crates/ocx_cli/src/app/context_options.rs:61,72,85,96,156`); `--config`, `--log-level`, `--global` are root-only (test `root_only_flags_stay_root_only`, `context_options.rs:~501`). `walk` already hides inherited globals from command flag rows (`read.rs:64-67`). The index intro says only "Options before the command name apply to every command", which omits that seven of them also work after it. `FlagEntry` (`docs.rs:~80`) has no field that records this.
- Invalid-value rule is done in code: every public `OCX_*` variable with a grammar is `on_invalid = Error` (`crates/ocx_env/src/vars.rs`, all public `Bool`/`TriBool` rows at `:35-407`), enforced by `ocx_env::check_declared` (`crates/ocx_env/src/lib.rs:157-175`); only foreign variables (`CI`, `GITHUB_ACTIONS`, `BUILDKITE`, ... `vars.rs:585-720`) stay lenient (`ocx_env/src/tests.rs:1044`). The current `TRUTHY_VALUES` text still lists four strict variables (`OCX_OFFLINE`, `OCX_FROZEN`, `OCX_NO_CONSENT`, `OCX_NO_VERIFY`) and calls "every other boolean variable" lenient. That is false at the head. `render.rs:921` places the text under `## Truthy values` on `reference/environment.md`.
- `website/src/content/docs/stability.md` does not exist at the head (D1 creates it). `reference/exit-codes.md` and `reference/command-line/index.md` link `../stability.md` and `../../stability.md`; both are dead until D1 lands. The anchors `#release-line` and `#levels` come from D1's page and the design's fixed-anchor list.
- `test/lint/test_reference_shape.py` reads `reference/exit-codes.md` (a `doc_type: reference` page): each prose paragraph at most two sentences, each heading an explicit `{#id}`. The command-line directory is skipped (`_GENERATED`, line 21). The exit-codes intro paragraph "Values are stable ... Exit numbers ... never reused." is already two sentences; the edit must keep it at two.
- `crates/ocx_schema/tests/docs.rs` helpers: `model()` (`:26`), `render()` (`:31`), `page()` (`:68`). `every_docs_url_in_the_help_text_lands_on_a_page_and_anchor` (`:345`) accepts an anchor declared on disk or in the generated body (`:387-392`), so a help link to `reference/command-line/#stability-levels` passes once D2's entry renders, with no D1 file needed. A help link to `stability/#...` needs D1's page on disk.
- No other reader of the old texts: a grep of `.claude`, `website/src`, `test`, `crates`, `scripts` for "Options before the command name", "stable across releases", "Strict:" found the generator source and the generated pages only (the `.claude/artifacts/adr_build_provenance.md` and `adr_package_test_scripting.md` hits are unrelated uses of "strict"). The `docs` model is read only by `docs.rs`, `docs/read.rs`, `docs/render.rs`, `tests/docs.rs` and `crates/ocx_schema/src/main.rs:14`.

### Step 1: Fix the three stale generated texts and mark which root flags also work after the command
- Files: `crates/ocx_schema/src/docs.rs`, `crates/ocx_schema/src/docs/read.rs`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/tests/docs.rs`
- Red first: `crates/ocx_schema/tests/docs.rs::generated_texts_state_the_frozen_behaviour`: (a) the `reference/environment.md` body contains `exit 78` in the truthy section and contains neither `Strict:` nor `Lenient:`; (b) `ocx_env::all()` filtered to `Visibility::Public` with `EnvValue::Bool` or `TriBool` and `!is_pattern()` is non-empty and every row has `on_invalid == OnInvalid::Error` (ties the sentence to the source, with a reader floor); (c) the `reference/exit-codes.md` body contains `../stability.md#release-line` and no longer contains `stable across releases`; (d) the `reference/command-line/index.md` intro contains `after the command name`, and exactly the model's global flags with `global == true` render the fact line `- Also accepted after the command name`, count equal to 7 (floor at least 1). Red today because the old texts are in place, `FlagEntry.global` does not exist (test does not compile until the field is added, so write the field as the first edit of the red commit), and the index has no such fact.
- Change:
  1. `docs.rs:~80` `FlagEntry`: add `pub global: bool` with a doc line "The flag also works after the command name."
  2. `read.rs:~108-130` in `flags()`: set `global: arg.is_global_set()` in the `FlagEntry` literal (only the `root == true` call matters; command flags keep `false` because inherited globals are filtered).
  3. `render.rs:340`: intro becomes `Options before the command name apply to every command. Those marked below also work after it. Each command group has its own page.` (generated pages in this directory are exempt from the shape lint).
  4. `render.rs:575-592` `global_flag_entry`: when `flag.global`, push the fact `- Also accepted after the command name`.
  5. `render.rs:661` `TRUTHY_VALUES`: replace the two bullets with `- A public `OCX_*` boolean exits 78 naming the variable on any other value.` and `- A boolean owned by another tool, such as `CI`, logs a warning and uses its default.`; keep the table.
  6. `render.rs:1206`: `Values are stable across releases, so branching on `$?` is supported.` becomes `Values are frozen from 0.7.0 ([stability](../stability.md#release-line)), so branching on `$?` is supported.` The test `exit_codes_header_names_the_live_ocx_codes_and_no_retired_one` (`tests/docs.rs:141`) splits on `". "` and must still find the `specific to OCX` sentence unchanged.
- Test: `cargo test -p ocx_schema --test docs generated_texts_state_the_frozen_behaviour`
- Commit subject: `docs: the command-line index, the truthy-values note and the exit-codes intro match the frozen behaviour`

### Step 2: Add the stability level to the docs model and the `#stability-levels` index entry
- Files: `crates/ocx_schema/src/docs.rs`, `crates/ocx_schema/src/docs/read.rs`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/tests/docs.rs`
- Red first: `crates/ocx_schema/tests/docs.rs::experimental_commands_carry_the_prefix_and_the_index_lists_them`: from `model()` collect commands with `stability != "stable"`; assert (1) at least 1 such command (reader floor) and the count equals the number of `ocx::command::leaf::Leaf::ALL` entries whose `stability() != Stable` and whose `path()` appears among `model().commands` (source count, not a literal); (2) for each `experimental` command, `summary` starts with `(experimental)` and the rendered page of its group contains `(experimental)` after its `## `ocx <path>`` heading; (3) the index page holds `## Stability levels {#stability-levels}`, whose table has exactly one row per non-stable command and no row for a stable one, and the index page has at most `MAX_ENTRIES_PER_PAGE` `## ` headings. Red today because `CommandEntry.stability` does not exist and `Leaf::stability()` returns `Stable` for every leaf, so the floor of at least 1 fails.
- Change:
  1. `docs.rs:64-77` `CommandEntry`: add `pub stability: String` ("stable", "experimental" or "internal").
  2. `read.rs:~72-80` in `walk()`: fill it with a helper `stability_of(path: &[String]) -> &'static str` that finds the leaf with `Leaf::ALL.iter().find(|leaf| leaf.path() == path)` and returns `leaf.stability().as_str()`, else `"stable"` (groups).
  3. `render.rs` after the `Command pages` push (`~:317-335`), before `Anchors on other pages`: when at least one command is non-stable, push `entry(vec!["## Stability levels {#stability-levels}", "A command not listed here is stable. See [Stability](../../stability.md#levels) for what each level promises.", "| Command | Level |\n| --- | --- |\n<rows>"])`, one row per non-stable visible command in path order, written as `` `ocx <path>` `` and the level word. Collect `(path, level)` from `model.commands`, not from `Leaf`.
  4. No badge code: the `(experimental)` prefix reaches `command_entry` through the summary.
  5. Tell the integration step to regenerate `website/src/content/docs/reference/command-line/index.md`, `reference/exit-codes.md`, `reference/environment.md` (no worker commits them).
- Test: `cargo test -p ocx_schema --test docs experimental_commands_carry_the_prefix_and_the_index_lists_them`
- Commit subject: `docs: the command-line reference lists every experimental and internal command in a stability table`

### Already done in phase 1
- C1: seven root flags are global (`crates/ocx_cli/src/app/context_options.rs:61,72,85,96,156`; `crates/ocx_console/src/options/format.rs:15,21`). Only the generator text and the marker are left.
- Invalid public `OCX_*` values exit 78 for every public variable with a grammar (`crates/ocx_env/src/lib.rs:157-175`, `crates/ocx_env/src/vars.rs`). Only the generated sentence is left.
- Exit code 88 is in `ExitCode::ALL`; `EXIT_CODE_COUNT = 14` in `crates/ocx_schema/tests/docs.rs:24` already matches, so no change there.
- `Stability` enum, `as_str()` and `Leaf::stability()` stub exist (`crates/ocx_cli/src/command/stability.rs`); the rows are STAB-HELP's, not D2's.

### Outside the file set
- `crates/ocx_cli/src/command/stability.rs`, `command.rs`, `command/*.rs`: STAB-HELP owns the rows and the `(experimental)` prefix; D2 only reads them.
- `website/src/content/docs/stability.md`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`: D1 (the link targets `#release-line` and `#levels` live there).
- Generated, regenerated once by integration: `website/src/content/docs/reference/command-line/index.md`, `reference/exit-codes.md`, `reference/environment.md`. `crates/ocx_schema/tests/golden/cli.json` is CLI-JSON's and STAB-HELP's, not D2's; D2 does not touch it.
- Files on the list needing no change beyond Steps 1-2: none missing. `crates/ocx_schema/BUILD.bazel` needs no change (no new data file).
- `website/tests/glossary.test.mjs:87` ("six generated single pages") stays true: no new page.

### Reversed decisions
- `render.rs:661` pinned "four strict variables, the rest lenient"; new text: every public `OCX_*` boolean exits 78, foreign ones stay lenient. Site: the constant; the ADR row (`adr_ocx_interface_contract.md:340`) is superseded on the record by `adr_interface_freeze.md:349`, not edited here.
- `render.rs:1206` pinned "Values are stable across releases"; new text links the release line of the stability page.
- `render.rs:340` pinned "Options before the command name apply to every command" as the whole story; new text adds the after-command marker.

### Risks
- Order: STAB-HELP rows must land before D2 step 2, or the floor of at least 1 stays red. If STAB-HELP adds help links to `reference/command-line/#stability-levels` before D2, the test `every_docs_url_in_the_help_text_lands_on_a_page_and_anchor` is red until D2 step 2 lands; STAB-HELP should add that link after D2 or the integration step should reconcile it. Not established which order the orchestrator takes.
- D1 ordering: the exit-codes and index links are dead until `stability.md` with `#release-line` and `#levels` exists. Narrow tests do not check this; the website link check and `task website:check` do, at integration.
- The internal rows are three (`launcher exec`, `launcher shim`, `shell state`). The table shows only visible ones, so the launcher leaves never appear; the test derives the count from the model.
- The foreign-boolean sentence says "logs a warning". Established only for `Bool` rows (`ocx_env/src/tests.rs:1044`, `vars.rs:661` comment); `DO_NOT_TRACK` and `OTEL_SDK_DISABLED` are `TriBool` with their own gate warning. Not established whether any foreign boolean logs nothing.
- `FlagEntry.global` and `stability: String` are small additions beyond the design stub; if the planner wants a typed `Stability`, `Stability` needs `Default` in `stability.rs` (STAB-HELP's file).

## D1: Stability policy page, glossary row, sidebar, roadmap

### Facts
- No `stability.md` is tracked at 7508900e3 (`git ls-files | grep -i stability` finds only `crates/ocx_cli/src/command/stability.rs`). The new page is the only one; ARGS-EVO-10 searches `**/stability.md` and counts three patterns (`.claude/skills/cli-json-reference/surface-evolution.md`, the shell block after the ARGS-EVO-10 row): `breaking.*(major|minor)`, `deprecat.*minor`, `(before|pre-) ?1\.0`. Each count must be at least 1, so the page needs one line per pattern. Plan section 4 text (design): "Before 1.0, a breaking change to a stable item waits for 1.0, and a breaking change to an experimental item ships in a minor release." and "A deprecation ships in a minor or patch release."
- Model page: `website/src/content/docs/security.md:1-22`. Front matter `title`, then `<!-- doc_type: explanation -->` on line 4, an opening sentence, `## Heading {#anchor}` sections, link definitions under `<!-- internal -->` at the bottom (docs-style reference-style links). Anchors that exist for linking: `security.md#supported-versions` (line 20), `reference/machine-interface.md#machine-interface-versions` (line 29), `#machine-interface-error-document` (line 73), `reference/exit-codes.md#exit-88` (line 710).
- Content source is `.claude/artifacts/adr_interface_freeze.md`: section "Release line" (lines 121-130: 0.7.0 freeze, 0.7.x adds only, 0.8 fixes only, 1.0 next break; interface list and not-interface list), "Stability levels" (lines 175-187: stable, experimental with "Becomes stable or is removed by 0.8.0", internal; experimental at 0.7.0 is vendor, export, import and their package variants, 6 leaves; internal is the launcher family, shell state and the `__OCX_*` variables; no runtime opt-in), "Deprecation" (lines 295-304: exact warning line `warning: <old> is deprecated and will be removed in 1.0.0; use <new>`, tombstone `error: <old> was removed in 1.0.0` then `help: use <new>`, 12 tombstones for 0.7.0 removals, e.g. `error: 'run' was removed in 0.7.0`, tombstones checked before clap and plugin lookup), Breaks (line 133: announced by the `!` commit subject; the changelog is generated).
- Sidebar: `website/astro.config.mjs:220-224`, group `Project` holds `page('Roadmap', '/roadmap/')`, `page('Changelog', '/changelog/')`, `page('Security', '/security/')`. Add `page('Stability', '/stability/')` after Security (design says this group).
- Page inventory: `.claude/artifacts/docs_ia.md:958` row `| — | security.md | explanation | — | misc | project |`. Add `| — | stability.md | explanation | — | misc | project |` after it. `docs_ia.md:1348` ("**Project** (`project`): `roadmap.md`, `changelog.md`, `security.md`.") and `:1350` ("The `project` group keeps `roadmap`, `changelog` and `security`.") name the group members and need `stability.md`. The reader is `website/tests/cluster-set.test.mjs:20-27` (rows of 6 cells, page ends in .md/.mdx, `misc` is in CLUSTERS); the first test reads only the inventory, the second needs a built dist and fails on a built page absent from the inventory.
- Glossary: `website/src/data/glossary.json` has 178 rows; category `interface` has two rows, `detail-slug` (line 538) and `error-document` (line 555-564, the last of the category). Generator `website/scripts/glossary.mjs:19-33` already maps `interface` to "Machine interface". Add one row after `error-document`: id `stability-level`, term `stability level`, variants `stability level` and `stability levels` only, definition one sentence, `learnMore` `stability/#levels`, category `interface`. Never `experimental` as a variant (GitLab usages: `website/src/content/docs/integration/gitlab-ci.md`, `guides/run-project-tools.mdx`, also `reference/project-file.md`, `reference/configuration.md`, `explanation/cosign-parity.mdx`, `guides/pin-signer-identity.mdx` contain the word). `website/tests/glossary.test.mjs` checks: unique ids and variants (:149), definitions free of `{ } < |` outside backticks (:145), `learnMore` source page and `{#anchor}` exist (:206-222; so the page needs `## Stability levels {#levels}`), the validator, and that `reference/glossary.md` equals `render()` (:227). No test pins the row count.
- `website/src/content/docs/reference/glossary.md` is generated by `node scripts/glossary.mjs` (`task website:glossary:generate`); the section "Machine interface" is at line 1085, rows are `### term {#id}`, then the definition, then `See [Title](/docs/...)`. Regenerate; never hand-edit.
- Roadmap: `website/src/content/docs/roadmap.md:73` `| Stable CLI semver | Planned | — |` in the Hardening table. Change to `| Stable CLI semver | Shipped | [Stability][stability] |` and add `[stability]: ./stability.md` under `<!-- internal -->` (the file ends with that block, lines 80-83, reference-style links).
- Also scanned by existing website tests: `website/tests/glossary.test.mjs:81` (no glossary avoid form in hand-written prose; the new page is scanned), `website/tests/product-name.test.mjs` (a bare lowercase `ocx` in prose fails; write OCX, `ocx` only in code font), `test/lint/test_docs_quality_gate.py` per docs-quality (declaration comment in first 12 lines, sentences at most 25 words, explicit `{#kebab-id}` on every cross-linked heading).
- No other page links to `stability.md` today (grep over `website/src` for stability finds only the unrelated `multi-platform.mdx:71` anchor `#stability`). No redirect or `old-urls.txt` change is needed for a new page (not established: nothing reads the sidebar order).
- The link target `reference/command-line/#stability-levels` (design) does not exist until D2 adds the `## Stability levels {#stability-levels}` entry to the generated `reference/command-line/index.md` (the head index has no such heading). Plan order puts D2 before D1.

### Step 1: Add the stability policy page with its sidebar entry, inventory row and roadmap status
- Files: `website/src/content/docs/stability.md`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `website/src/content/docs/roadmap.md`
- Red first: `website/tests/cluster-set.test.mjs` is the wrong direction (it passes without the page). Use a new test `website/tests/stability-policy.test.mjs`::`the only stability.md carries the three ARGS-EVO-10 patterns`: asserts exactly one tracked file named `stability.md` under the repo (walk `website/src/content/docs`, plus `git ls-files` is not available to node, so walk the repo minus `node_modules`, `.git`, `target`, `dist`), that its text matches each of `/breaking.*(major|minor)/i`, `/deprecat.*minor/i`, `/(before|pre-) ?1\.0/i`, that `astro.config.mjs` contains `'/stability/'`, that `docs_ia.md` section 5 has a `stability.md` row in cluster `misc`, and that the page contains `{#release-line}`, `{#interfaces}`, `{#not-an-interface}`, `{#levels}`, `{#deprecation}`, `{#breaking-changes}` and a link to `exit-codes.md` and no `88` digit string. Red today because the file does not exist (the walk finds zero). Add the file to the `test` script in `website/package.json:9` (the script lists test files explicitly) and keep it off the dist-dependent set. A worker may instead fold these assertions into `website/tests/cluster-set.test.mjs`; the separate file keeps the owner of `cluster-set.test.mjs` free.
- Change:
  1. Create `website/src/content/docs/stability.md`: front matter `title: "Stability"`, `<!-- doc_type: explanation -->`, an opening sentence stating what the page governs (DOC-TYPE-26). Sections with fixed anchors: `## Release line {#release-line}` (table or list from ADR lines 121-130; link `security.md#supported-versions` instead of restating it; one line carries the "Before 1.0 ... breaking ... minor" sentence); `## Interfaces {#interfaces}` (the ADR interface list; link `reference/machine-interface.md`); `## Never an interface {#not-an-interface}` (plain-text output, help wording, log lines, the layout under `OCX_HOME`, progress output; JSON reports carry paths); `## Stability levels {#levels}` (stable, experimental, internal as in ADR 175-187; the `(experimental)` help prefix; no runtime opt-in; "becomes stable or is removed by 0.8.0"; link the generated table `reference/command-line/index.md#stability-levels` once D2 has landed, otherwise link the index without the anchor); `## Deprecation and removal {#deprecation}` ("A deprecation ships in a minor or patch release"; the exact warning line and tombstone lines in code fences; removal at 1.0.0); `## Breaking changes {#breaking-changes}` (announced in the changelog by version, per `reference/machine-interface.md#machine-interface-versions`). The pending-work exit code is only linked: `reference/exit-codes.md`, no number in prose (the ADR pins in alignment sections 3 and 5 stay out of the page). Reference-style links at the bottom under `<!-- internal -->`.
  2. `website/astro.config.mjs:223` add `page('Stability', '/stability/'),` after Security.
  3. `.claude/artifacts/docs_ia.md:958` add the row; `:1348` and `:1350` add `stability.md` to the Project list.
  4. `website/src/content/docs/roadmap.md:73` set Shipped with the link; add the `[stability]` definition.
  5. Add the new test to `website/package.json:9`.
- Test: `cd website && node --test tests/stability-policy.test.mjs tests/cluster-set.test.mjs tests/product-name.test.mjs`
- Commit subject: `docs(stability): publish the 0.7.0 stability policy page and mark stable CLI semver shipped`

### Step 2: Add the stability level glossary row
- Files: `website/src/data/glossary.json`, `website/src/content/docs/reference/glossary.md`
- Red first: `website/tests/glossary.test.mjs`::`data: every internal learnMore reaches an existing page and anchor` cannot be red for a missing row. Add to `website/tests/stability-policy.test.mjs` (step 1 file) the case `the glossary has one stability-level row and never an experimental variant`: parses `glossary.json`, expects a row `id === 'stability-level'`, `category === 'interface'`, `learnMore === 'stability/#levels'`, variants deepEqual `['stability level', 'stability levels']`, and no row lists `experimental` as a variant. Red today: the row is absent. Step 2 depends on step 1 (the `learnMore` anchor must resolve).
- Change:
  1. `glossary.json`: insert the row after `error-document` (after line 564). Definition, one sentence, no `{ } < |`: how far a command may still change, stable, experimental or internal.
  2. Run `node scripts/glossary.mjs` (inside `website`, via `ocx exec -- ` the pinned node) to regenerate `reference/glossary.md`; commit the regenerated file (this is a hand-source plus its generated page, the glossary pair owned by this package, not an integration-owned generated file).
- Test: `cd website && node --test tests/glossary.test.mjs tests/stability-policy.test.mjs`
- Commit subject: `docs(glossary): add the stability level term`

### Already done in phase 1
- Nothing for the website. Phase 1 left only the Rust stub `crates/ocx_cli/src/command/stability.rs:28-31` (`Leaf::stability()` returns Stable for every leaf); the table rows belong to STAB-HELP.

### Outside the file set
- `website/src/content/docs/reference/command-line/index.md` (generated) and `crates/ocx_schema/src/docs/{read,render}.rs`, `crates/ocx_schema/tests/docs.rs`: D2 owns the `## Stability levels {#stability-levels}` entry and the intro and exit-codes text fixes. D1 only links it.
- `website/src/content/docs/reference/machine-interface.md`: D4 owns it. D1 links its existing anchors only.
- `website/src/content/docs/reference/exit-codes.md` (generated; the "Values are stable across releases" sentence is D2's to relink to `stability.md#release-line`).
- `.claude/rules/subsystem-interface-contract.md`, `AGENTS.md` stability tiers: D7 (phase 4).
- `website/tests/glossary.test.mjs`: needs no edit; its generated-page test passes once the page is regenerated.

### Reversed decisions
- `website/src/content/docs/roadmap.md:73`: "Stable CLI semver | Planned" becomes "Shipped" with a link to the page (site rewritten here).
- No ADR, rule or test pins "no stability promise" on a website page (grep of `website/src/content/docs` for pre-1.0 wording found only unrelated mentions in versioning, execution-records and install pages, not read in detail; not established whether any says the CLI is unstable).

### Risks
- Link to `reference/command-line/#stability-levels` is a dead anchor if D1 lands before D2; the built-site link checker (`task website:lint:links`) would fail. Mitigation in step 1 text: link without the anchor unless D2 is already in the branch.
- The page states facts about commands that STAB-HELP has not yet marked (6 experimental, 3 internal leaves). Text matches the ADR, which names three internal leaves since 2026-12-13.
- The glossary auto-linker will link "stability level" in all hand-written prose after the row lands, including on `stability.md` itself (self-link behaviour of the theme matcher not established); a `website:build` run is needed to confirm no layout or DOM-budget issue (900-element page budget, not measured).
- The tombstone retention period is an owner question in the design text; the ADR says only "removed at 1.0.0, then a tombstone" (line 85). The page must not state how long a tombstone stays. Not established whether the owner answered.
- Node tests listed in `website/package.json:9` are explicit; a new test file not added there never runs in `website:test`.
- The design file for D1 says link `security.md#supported-versions`; that section currently reads "Only the latest release receives security updates." This conflicts with a 0.7.x/0.8 line only if read as a version list; no conflict established.

## TEST-ISO: Unit tests that build index sources read the environment seam under the environment lock

### Facts
- The only listed file, `crates/ocx_cli/src/app/context.rs`, exists (4322 lines). Its test module starts at line 1906.
- The race. `Context::build_index_sources` (`crates/ocx_cli/src/app/context.rs:991`) reads `OCX_ALLOW_YANKED` at line 1016 with `allow_yanked_setting(&Inherited::from_process_env())` (`:1705`). It does so only after the early returns for `!online` (`:1002`) and for a config without `registries` (`:1006`).
- `OCX_ALLOW_YANKED` is declared `on_invalid = Error` (`crates/ocx_env/src/vars.rs:162`). An invalid value therefore makes `build_index_sources` return `InvalidEnv`, and the unlocked tests `.unwrap()` or `.expect()` it.
- The writer is `an_invalid_hardening_value_exits_78_naming_the_key_and_never_the_value` (`context.rs:4208`). It takes `ocx_env::overrides::lock()` (`:4217`) and sets every `Bool` and `Error` variable, `OCX_ALLOW_YANKED` among them, to a bad value (`:4218`).
- The seam readers (`ocx_env::overrides::get`, `crates/ocx_env/src/lib.rs:568`) never take `TEST_LOCK` (`crates/ocx_env/src/overrides.rs:30`). Only `EnvLock::acquire` (`:98`) does. So an unlocked reader sees whatever a locked test has set at that moment.
- `EnvLock` wraps a plain `std::sync::Mutex` guard (`overrides.rs:93-103`). It is not re-entrant, so a second `lock()` on the same thread deadlocks.
- Unlocked tests that reach line 1016 (online and with a `registries` table). Via `build_test_sources` (`:2331`): `build_index_sources_is_empty_without_an_index_bearing_registry` (`:2723`, second call only), `build_index_sources_builds_one_per_index_bearing_namespace` (`:2753`), `build_index_sources_never_leaks_trusted_hosts_across_namespaces` (`:2774`), `build_index_sources_reflects_the_mirrors_index_override_for_its_own_host` (`:2943`), `build_index_sources_ignores_a_mirrors_index_entry_keyed_by_an_unrelated_host` (`:2975`), `build_index_sources_surfaces_the_plain_http_gate_error_through_the_wiring` (`:3002`), `build_index_sources_skips_an_empty_index_value` (`:3041`), `chain_mode_and_sources_chains_every_index_source_before_the_registry` (`:3241`).
- Via `fetch_wired_catalog` (`:2434`): `the_wired_check_accepts_a_catalog_signed_by_a_listed_key` (`:2495`), `the_wired_check_refuses_a_catalog_signed_by_an_unlisted_key_under_enforce` (`:2509`). Via `check_mode_of` (`:2528`): `ocx_sh_source_carries_a_warn_check_by_default` (`:2556`) and `index_signature_off_attaches_no_check` (`:2564`) (the registry shape of these two was not read; not established whether each reaches line 1016).
- Via `build_online_with_local_mirror` (`:2646`): `enforce_through_a_mirror_builds_no_source_and_does_not_fail_the_build` (`:2670`) and `warn_through_a_mirror_builds_nothing_and_does_not_refuse` (`:2689`). The offline sibling `enforce_through_a_mirror_does_not_refuse_offline` (`:2676`) returns before the read.
- Via `build_with_views` (`:3092`): the five tests at `:3126`, `:3154`, `:3176`, `:3199`, `:3222`. Direct `Context::build_index_sources` calls in test bodies: `the_env_opt_out_still_builds_the_check_and_each_command_resolves_it` (`:2570`), `resolved_keeps_the_verifier_of_an_enforce_or_warn_source_only_when_the_check_is_on` (`:2612`), `enforce_without_any_signer_list_fails_the_build` (`:2695`), `build_index_sources_threads_the_merged_extra_roots_into_the_physical_client` (`:2853`).
- Not racing: `build_index_sources_is_empty_when_offline` (`:2741`) and `chain_mode_and_sources_chains_the_registry_alone_when_no_index_sources` (`:3272`) return before the read or never call it.
- Tests that already hold the lock: every `try_init` test from `:3510` to `:4208` (`let env = ocx_env::overrides::lock()`), through `context_over_home` (`:3429`), `try_context_with` (`:3450`) and `context_receiving` (`:3632`). Their `try_init` runs `build_index_sources` (`:471`) while they hold the lock. That is safe.
- No lock-holding test calls `build_test_sources`, `fetch_wired_catalog`, `check_mode_of`, `build_online_with_local_mirror`, `build_with_views` or `Context::build_index_sources` directly (read from the per-test hit table; the two groups are disjoint). So a lock taken inside those helpers cannot deadlock today.
- Other `Context::try_init` callers in unit tests hold the lock: `crates/ocx_cli/src/app/seam.rs:846`, `crates/ocx_cli/src/command/toolchain_env.rs:670`, `crates/ocx_cli/src/command/self_group/activate.rs:4372`. No other file calls `build_index_sources` (`grep` over `crates/ocx_cli/src`). A crate-wide census of every unlocked test that reads any seam variable was not done; only `context.rs` and the `try_init` callers were.
- Production code is not affected: `try_init` already reads the same variable at `:452` before `:471`, so an invalid value is refused there first.

### Step 1: Make the index-source test builders hold the environment lock
- Files: `crates/ocx_cli/src/app/context.rs`
- Red first: `crates/ocx_cli/src/app/context.rs`, new test `building_index_sources_waits_for_the_environment_lock`. A setter thread takes `ocx_env::overrides::lock()`, sets `OCX_ALLOW_YANKED` to `SECRET` and signals over a channel. The test then starts a second thread that calls `build_test_sources(true, &config_with_registries(&[("corp.example", Some("https://index.corp.example"))]), &BTreeMap::new())` and sends `.is_ok()` back. Assertion: `builder_rx.recv_timeout(Duration::from_millis(200))` is `Err(Timeout)` while the setter still holds the lock. Then the test releases the setter and asserts the builder answers `true`. Red today because `build_test_sources` takes no lock, so it returns `Err(InvalidEnv)` at once and the 200 ms wait returns `Ok(false)`. Green after the fix: the builder blocks until release and then sees an unset variable. The red case is deterministic. The green case never races, because the release happens only after the timeout.
- Change:
  1. Add `let _env = ocx_env::overrides::lock();` as the first statement of `build_test_sources` (`:2331`), `fetch_wired_catalog` (`:2434`, async, the guard lives across awaits as in `context_over_home` at `:3429`), `check_mode_of` (`:2528`), `build_online_with_local_mirror` (`:2646`) and `build_with_views` (`:3092`). Give each a one-line doc sentence saying it takes the lock and must not be called with one held.
  2. Add the same line to the four tests that call `Context::build_index_sources` directly: `:2570`, `:2612`, `:2695`, `:2853`.
  3. Add the new test next to `build_test_sources`. It needs `std::sync::mpsc` and `std::thread`, with the config built inside the builder thread so no non-`Send` value crosses.
  4. Leave `an_invalid_hardening_value_exits_78_naming_the_key_and_never_the_value` (`:4208`) untouched; ENV-CLEANUP rewrites it.
- Test: `cargo test -p ocx --lib app::context::tests::building_index_sources_waits_for_the_environment_lock` for the red/green case; then `cargo test -p ocx --lib app::context::tests::` once to prove no helper deadlocks (the whole `context.rs` module, not the workspace).
- Commit subject: `test(cli): hold the environment lock in the tests that build index sources`

### Already done in phase 1
- Nothing for this package. `check_hardening_env` and its test are still at `crates/ocx_cli/src/app/context.rs:1883` and `:4208`, and `ocx_env::check_declared` (`crates/ocx_env/src/lib.rs:157-167`) exists as the later replacement that ENV-CLEANUP wires in. This is the carry-over decision, not a phase-1 deliverable.

### Outside the file set
- ENV-CLEANUP edits the same file: it removes `check_hardening_env` (`:261`, `:1883`) and rewrites the test at `:4208`. The regions do not overlap this package. Proposed order: TEST-ISO first, as a small `test:` commit, so the rewritten hardening test lands on a file where the readers are already serialised. If ENV-CLEANUP runs first, this package still applies unchanged, as long as the rewritten test keeps taking the lock.
- Generated files (schema goldens, SDK golden, ledger, reference pages, `detail_rows.txt`): none are altered.
- Acceptance modules, doc scripts, website pages, rule files, SDK generator: no reader of this behaviour; no change.

### Reversed decisions
- None.

### Risks
- Not established: whether `ocx_sh_source_carries_a_warn_check_by_default` (`:2556`) and `index_signature_off_attaches_no_check` (`:2564`) reach the line-1016 read; locking inside `check_mode_of` covers them either way.
- Not established: other unlocked tests in the crate that read a seam variable without going through `context.rs`. Same hazard class, but outside this file and outside the stated race.
- A lock inside a helper is a trap for a future caller that already holds one (deadlock). The doc sentence and the full-module run are the guard. The alternative, a lock line in each of about 28 tests, avoids the trap but is a larger diff. Another alternative is to pass `allow_yanked` into `build_index_sources` from `try_init` (which already computed it at `:452`); it removes the read, but it is a production signature change, so not a `test:` commit.
- The new test uses a 200 ms wait. It cannot flake green-to-red, because a blocked builder stays blocked until the test releases it; a slow machine only makes the red case slower.
- A held `EnvLock` across an `await` in `fetch_wired_catalog` is not `Send`; the two callers are `#[tokio::test]` (current-thread) like the existing async lock holders. Not run (no cargo in this pass).

## ENV-CLEANUP: Remove check_hardening_env; an invalid log filter exits 78

### Facts
- Package list: `crates/ocx_cli/src/app/context.rs` and `crates/ocx_cli/src/tracing_init/log_settings.rs`. Both exist at 7508900e3. Nothing in this package edits a generated file (no `vars.rs` change in VAR.2 and VAR.3; VAR.7 changes the five declarations).
- `check_hardening_env` is declared at `crates/ocx_cli/src/app/context.rs:1883` (doc `:1878-1882`) and called at `context.rs:261` inside `Context::try_init`, after `retired_env_notices()?` (`:260`) and before `invalid_boolean_env_notices` (`:262`). It filters `on_invalid == Error && value == Bool` only.
- Phase 1 already made it dead weight: `ContextOptions::apply_env` calls `ocx_env::check_declared()?` first (`crates/ocx_cli/src/app/context_options.rs:183`), then `ocx_config::update::check_env()?` (`:184`). `check_declared` (`crates/ocx_env/src/lib.rs:165`) covers Bool, TriBool, Choice and Integer rows, public non-pattern, `on_invalid = Error`. `App::run_from` calls `apply_env` at `crates/ocx_cli/src/app.rs:146`, before the static bypass (`:158`) and before `Context::try_init` (`:195`). So the Bool subset in `try_init` can never fire in the shipped binary.
- Its only readers are the call at `context.rs:261` and the unit test `an_invalid_hardening_value_exits_78_naming_the_key_and_never_the_value` at `context.rs:4206-4233` (doc line `:4206`, fn `:4208`). Other mentions are prose: `context.rs:1843` (retired-env doc), `:1889` (`invalid_boolean_env_notices` doc "non-hardening boolean"), `:3923` (section comment "retired spellings and hardening switches"), `crates/ocx_cli/src/app/seam.rs:761` (test doc "invalid hardening switch"). Historic artifacts (`.claude/artifacts/plan_ocx_interface_contract.md:75` D-30, `research_interface_freeze_p1_steps.md`) name the function; they are records and stay.
- Coverage that remains after the deletion: seam test `seam_an_invalid_strict_value_exits_78_naming_the_key_and_never_the_value` (`seam.rs:762`, red state line `:763` already names `check_declared`), `crates/ocx_env/src/tests.rs:1000` `check_declared_refuses_an_invalid_public_value`, acceptance `test/tests/test_env_strict.py` (`test_an_invalid_closed_grammar_value_exits_78`, line 24).
- Invalid log filter today: `LogSettings::build_env_filter` (`log_settings.rs:111-157`) reads `OCX_LOG_CONSOLE`, then `OCX_LOG_LEVEL`, then `RUST_LOG` (`:117-121`) and calls `builder.parse(directives)?` (`:143`), returning `Box<dyn Error + Send + Sync>`. `init` (`:67-81`) and `init_with_progress` (`:90-105`) propagate it. `Context::try_init` wraps it as `.map_err(|e| anyhow::anyhow!("{e}"))?` (`context.rs:250-254`), so the error carries no classification and exits 1 (inferred from the classifier; not run). The filter is built before any subscriber exists, so `app::finish` (`crates/ocx_cli/src/app/boundary.rs:13`) logs the failure to no sink: stderr is empty. An explicit `--log-level` bypasses the env value (`:139-141`), so only the env path can fail.
- The other two `LogSettings` callers swallow the error with `.ok()`: `init_bypass_logging` (`crates/ocx_cli/src/app.rs:278-283`) and `plugin_dispatch::dispatch` (`crates/ocx_cli/src/app/plugin_dispatch.rs:30-34`). Static-bypass commands (`version`, `shell completion`, `self activate`, plugin dispatch) never build a filter on success, so an invalid filter exits 0 there today.
- The in-process seam installs no global subscriber and skips log init (`context.rs:249` `if !in_seam`; `seam.rs:162-165` says `OCX_LOG_LEVEL` and `RUST_LOG` are not read). A seam test cannot drive this change; the proof is a unit test on `log_settings.rs` plus one acceptance case.
- `InvalidEnv` (`crates/ocx_env/src/lib.rs:121`) is `ConfigError` (78), slug `invalid_env`, field `key: String`, names the key and never the value. `accepted()` returns `None` for a `String` row, so the message is "environment variable 'X' has an invalid value". It already travels inside `anyhow` and classifies to 78 (`crates/ocx_cli/src/exit` chain walk; the deleted test asserts it at `context.rs:4221`).
- Readers of an invalid log value: none in `test/tests` (grep of `OCX_LOG_LEVEL` and `OCX_LOG_CONSOLE` finds only valid values: `test_logging.py`, `test_env_contract.py:38`, `test_env_received_policy.py:435`). `crates/ocx_cli/src/tracing_init/log_settings.rs` has no test module. `OCX_LOG_LEVEL` and `OCX_LOG_CONSOLE` are `String` rows with no `on_invalid` token (`crates/ocx_env/src/vars.rs:352,354`), so they are `Default` today.
- The ADR already states the target: `.claude/artifacts/adr_interface_freeze.md:315`, exit 78 row: "an invalid log filter".
- Mirror, patch and auth type refusals already exit 78 at their readers: `MirrorConfigError` slug `mirror_config_invalid` (`crates/ocx_config/src/mirror.rs:124-127`), `PatchConfigError` slug `patch_config_invalid` (`crates/ocx_config/src/patch.rs:243-246`), `AuthError::InvalidType` (`crates/ocx_oci/src/auth/error.rs:13-18`), all `ConfigError`. Not driven by a run here.

### Step 1: Map an invalid log filter to InvalidEnv so it exits 78 with the key on stderr
- Files: `crates/ocx_cli/src/tracing_init/log_settings.rs`, `crates/ocx_cli/src/app/context.rs`, `test/tests/test_env_strict.py`
- Red first: `crates/ocx_cli/src/tracing_init/log_settings.rs` (new `#[cfg(test)] mod tests`)::`an_invalid_directive_in_the_log_env_is_an_invalid_env_naming_the_key`: under `ocx_env::overrides::lock()`, remove `OCX_LOG_CONSOLE` and `RUST_LOG`, set `OCX_LOG_LEVEL` to `[[bad`, call `LogSettings::default().build_env_filter(std::iter::empty())`, convert the error with `Box::<dyn std::error::Error + Send + Sync>::from(err)` so the test compiles before and after the type change, and assert `downcast_ref::<ocx_env::InvalidEnv>()` is `Some` with `key == "OCX_LOG_LEVEL"` and that `to_string()` lacks `[[bad`. Add a second case with only `RUST_LOG` set (key `RUST_LOG`) and a third with `OCX_LOG_CONSOLE` set beside a valid `OCX_LOG_LEVEL` (key `OCX_LOG_CONSOLE`, since it wins). Red today because the error is tracing's `ParseError`, so `downcast_ref` is `None`. The worker must first confirm `[[bad` is rejected by the pinned `tracing-subscriber` (not run here); if it parses, pick a directive that does not (for example `ocx_cli=banana`).
- Red first, acceptance: `test/tests/test_env_strict.py::test_an_invalid_log_filter_exits_78` (new, parametrized over `OCX_LOG_LEVEL` and `OCX_LOG_CONSOLE`, value `[[bad`, argv `config why`, the same command the module already uses for `OCX_JOBS` at line 46): `returncode == 78`, the key in stderr, the value in neither stream. Red today: exit 1 and empty stderr (inferred, not run). `test_env_strict.py` is a phase 1 module with no owner in phase 2; this package owns it.
- Change:
  1. `log_settings.rs:111` `build_env_filter`: return `Result<EnvFilter, ocx_env::InvalidEnv>`. Remember which variable supplied the directives (the `read(...)` chain at `:117-121`, which today yields only the string) and map a `builder.parse(directives)` failure to `InvalidEnv { key: <that variable's name> }`. Drop the tracing error text: it can quote the value. The `--log-level` branch (`:139-141`) parses a level string and cannot fail; keep it. Leave the `self.filter` fold (`:147-156`) alone: it logs and skips a bad directive.
  2. `log_settings.rs:67` `init` and `:90` `init_with_progress`: return `Result<(), ocx_env::InvalidEnv>` and update the `# Errors` docs. When the env filter is invalid, install the subscriber first from the level only (`console_level` or `INFO`, env ignored), then return the error, so `app::finish` has a sink and stderr shows `error: environment variable 'OCX_LOG_LEVEL' has an invalid value`. `app.rs:278` and `plugin_dispatch.rs:30` keep their `.ok()`; this makes their failure path print as well.
  3. `context.rs:250-254`: delete the `.map_err(|e| anyhow::anyhow!("{e}"))`, keep the `?` so the typed error reaches the classifier.
  4. Rewrite the `# Errors` line on `LogSettings::build_env_filter` (`log_settings.rs:109-110`) to name `InvalidEnv`.
- Test: `cargo test -p ocx tracing_init::log_settings` then `cd test && uv run pytest tests/test_env_strict.py -v`
- Commit subject: `fix(cli)!: an invalid OCX_LOG_LEVEL, OCX_LOG_CONSOLE or RUST_LOG filter exits 78 and names the variable`

### Step 2: Delete check_hardening_env and the prose that names it
- Files: `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/seam.rs`
- Red first: none exists. This is a deletion of code `check_declared` already covers, so behaviour is unchanged and no new assertion can be red. The guard is the existing `seam::tests::seam_an_invalid_strict_value_exits_78_naming_the_key_and_never_the_value` and `ocx_env` `check_declared_refuses_an_invalid_public_value`. The worker shows the guard can go red by temporarily commenting out `ocx_env::check_declared()?` at `context_options.rs:183`, seeing the seam test fail, then restoring it, before deleting the function.
- Change:
  1. `context.rs:1878-1888`: delete `check_hardening_env` and its doc.
  2. `context.rs:261`: delete the call. Keep the comment at `:259` ("Before any other read ...") on `retired_env_notices()?`.
  3. `context.rs:4206-4233`: delete the test `an_invalid_hardening_value_exits_78_naming_the_key_and_never_the_value`. It is the only writer of an invalid value under the env lock that the carry-over names as the isolation race with `build_test_sources`; its removal ends that race for this writer. Check that `ExitCode` and `ClassifyExitCode` (`context.rs:~4175`) and `SECRET` (`:3925`) still have users, or drop the unused import.
  4. Prose: `context.rs:1889` "non-hardening boolean" becomes "boolean whose declaration falls back to its default"; `context.rs:3923` section title drops "hardening switches"; `context.rs:1843` "flip a hardening switch" becomes "flip a switch"; `seam.rs:761` "invalid hardening switch" becomes "invalid strict value".
  5. Do not touch `invalid_boolean_env_notices` (`context.rs:1889`): foreign booleans still reach it.
- Test: `cargo test -p ocx --lib app::context::tests` then `cargo test -p ocx --lib app::seam`
- Commit subject: `chore(cli): drop check_hardening_env, apply_env refuses every invalid strict value`

### Already done in phase 1
- `ocx_env::check_declared` covers Bool, TriBool, Choice and Integer rows and runs first in `apply_env` (`crates/ocx_env/src/lib.rs:165`, `crates/ocx_cli/src/app/context_options.rs:183`); the plan row "Remove check_hardening_env" is therefore only the deletion.
- `ocx_config::update::check_env` refuses `OCX_UPDATE_CHECK_INTERVAL` (`crates/ocx_config/src/update.rs:261`, called at `context_options.rs:184`); the rule text in `.claude/rules/subsystem-cli.md:205` already says an invalid env value exits 78.
- The dead warn branches for `OCX_JOBS` and `OCX_NO_MODIFY_PATH` are gone: `context.rs:1621-1623` and `crates/ocx_cli/src/command/self_group/setup.rs:307-314` read the value silently and say `apply_env` refused it. Only `crates/ocx_project/src/activate.rs:92-101` (`pinned_from_env`) still warns on an unparsable `OCX_TOOLCHAIN_PINNED`; it is unreachable but harmless, an optional `chore:` outside this list.
- `test_env_strict.py` exists with the cases for the closed-grammar rows (`:24-67`).

### Outside the file set
- Generated files: none changes in steps 1 and 2. VAR.7 (the labels of R28) changes the cli.json golden, the `crates/ocx_schema/contract/ledger.toml` G14 rows (one per variable) and `website/src/content/docs/reference/environment.md`, all of them integration's.
- `crates/ocx_env/src/vars/tests.rs:272-292` (`STAYS_DEFAULT` list of the four rows): changes in VAR.7.
- `test/tests/test_env_strict.py`: shared with no other package in this list; this package owns the new case. Not on the package list, so it is an extra file.
- The seam `seam.rs` doc line `:761`: on the list only through step 2; seam.rs is otherwise owned by whichever package edits the seam.
- TEST-ISO (the env-lock race on `build_test_sources` and `Context::build_index_sources` in `context.rs` tests): step 2 deletes the one test that writes an invalid value under the lock, so TEST-ISO should land after ENV-CLEANUP or re-check whether any race is left. Both edit `crates/ocx_cli/src/app/context.rs`: do not run them in parallel.
- `.claude/rules/subsystem-cli*.md`: D8 follows the CLI and environment fixes; no rule file names `check_hardening_env`, and `subsystem-cli.md:205` is already correct.

### Reversed decisions
- Site `crates/ocx_cli/src/app/context.rs:1878-1882`: "a hardening switch must never fall open on a typo, checked at context init" becomes: the single check is `ocx_env::check_declared` in `apply_env`.
- Site `crates/ocx_cli/src/app/context.rs:250-254`: a log-init failure is a plain `anyhow` message (exit 1) becomes a typed `InvalidEnv` (exit 78).
- Site `.claude/artifacts/plan_ocx_interface_contract.md:75` (D-30 names `check_hardening_env`): a historic record, left as written.

### Risks
- Not established by a run: that `[[bad` is rejected by the pinned `tracing-subscriber` filter parser; that today's exit is 1; that `config why` reaches `Context::try_init` offline in the acceptance harness (the existing `OCX_JOBS` case suggests it does). Run each red once before trusting it.
- Static-bypass commands exit 78 on an invalid filter too (decided 2026-12-13): `apply_env` validates the filter through a `LogSettings::check_env` beside `update::check_env`, one more edit in `crates/ocx_cli/src/app/context_options.rs`, which VAR.2 owns.
- Exit code 1 to 78 on a released surface: the `!` in the step 1 subject holds only if a 0.6.8 binary did not exit 78 already. Read at `git show v0.6.8:crates/ocx_cli/src/tracing_init/log_settings.rs` (a boxed error from `build_env_filter`, so exit 1) and `git show v0.6.8:crates/ocx_cli/src/app.rs` (static-bypass callers swallow it): the `!` stays. VAR.2 repeats the check before its commit. Whether the compat gate or the ledger needs a row for this exit change is the gate's verdict.
- Declaration flip (R28, VAR.7): `plan_interface_freeze_p1.md:69-71` says ENV-CLEANUP flips `OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE`, `OCX_MIRRORS`, `OCX_PATCHES` and `OCX_AUTH_{REGISTRY}_TYPE` to `on_invalid = Error`. `check_declared` skips `String` and `Json` rows and patterns, so the flip is a label only. The seam test at `crates/ocx_cli/src/app/seam.rs:762` sets every `Error` row to an invalid value and expects 78 from `status`: the two log rows get their own invalid value, and `OCX_MIRRORS`, `OCX_PATCHES` and `OCX_AUTH_{REGISTRY}_TYPE` are exempt by name (their readers refuse them; `OCX_PATCHES` is swallowed when a patch tier decides the world, `crates/ocx_cli/src/app/context.rs:507-517`, ADR 7.13; `OCX_MIRRORS` is read with `.ok()?` at `crates/ocx_config/src/loader.rs:178`). The flip needs one G14 ledger row per variable and the edit of `crates/ocx_env/src/vars/tests.rs:272-292`. Both are planned.
- `RUST_LOG` is a foreign row and cannot be declared `Error`; step 1 still names it as the key when it supplied the bad directive. The message then says "environment variable 'RUST_LOG' has an invalid value" with no accepted-grammar text.

## WS2: Render marker file and keys

### Facts
- The marker is `RenderStampV2` in `crates/ocx_store/src/file_structure/state_store.rs:179-205` (`#[serde(deny_unknown_fields)]`). Fields on the wire today: `v`, `home`, `scope`, `shell_dir`, `previous_shell_dir`, `fingerprint`, `generation`, `names`, `bin_fingerprint`, `link_fingerprint`. The file name is the constant `RENDER_STAMP_V2_FILE = "render_stamp.v2.json"` (`state_store.rs:22`). Paths come from `render_stamp_v2_file(key)` (`:353`) and `global_render_stamp_v2_file()` (`:358`); read is `render_stamp_v2` (`:364`, unparsable or `v != 2` reads as `None`, gate at `:383`); write is `set_render_stamp_v2` (`:399`).
- Final names (plan correction 8, rename table rows a251, a262, a265, a269, a278): file `render_marker.json`; `v` becomes `schema_version` (value stays 2, gate unchanged); `home` becomes `toolchain_tree`; `shell_dir` becomes `render_dir_name`; `previous_shell_dir` becomes `previous_render_dir_name`. `toolchain_tree` equals the phase 1 key `ShellStateReport.toolchain_tree` (already used by `test/tests/test_toolchain_activate.py:1149`), so the open question about the name is closed.
- Not touched: the v1 stamp `RenderStamp` (`state_store.rs:15,128`, file `render_stamp.json`, keys `v` and `home`) is released and stays. The prompt gate still reads it (`crates/ocx_package_manager/src/activation.rs:873-879`). The accessors and Rust field names (`render_stamp_v2`, `shell_dir`, `RenderStampScope`) are internal; the plan keeps them, so renames are `#[serde(rename = ...)]` only. `RenderStampV2` has no `JsonSchema` derive, so no schema golden, SDK golden or ledger row changes.
- Old-file behaviour (ADR on-disk notes, `adr_interface_freeze.md:283-289`): the new binary never opens `render_stamp.v2.json`; `render_stamp_v2()` returns `None` at the new path, callers re-render once, `ocx clean` skips a home with no marker (`crates/ocx_package_manager/src/tasks/clean.rs:458-500`). The old file stays on disk, inert. Whether a v0.6.8 binary wrote the v2 file is not established (rename row a265 says "partly"); the v1 file is what 0.6.8 certainly wrote.
- Every reader of the file name or a changed key, at the head:
  - Rust unit tests: `state_store.rs:1444-1449` (path assertions), `:1487-1499` (inserts key `"v": 3` into the serialised value; after the rename it would add an unknown field, fail `deny_unknown_fields` and read `None` for the wrong reason), `crates/ocx_package_manager/src/tasks/render_toolchain.rs:3704` (hard-coded `"render_stamp.v2.json"` in the test `a_render_touches_nothing_in_the_project_state_directory_but_the_stamp`), `crates/ocx_package_manager/src/activation.rs:4268-4279` (test `v2_stamp_with_an_unknown_version_reads_absent` does `text.contains("\"v\": 2")` and a `replace` to `"v": 9`; this file is not on the package list and must change).
  - Rust tests that go through accessors only and need no change: `activation.rs:848-859`, `clean.rs:423-424,461-486,1791-2115`, `render_toolchain.rs` (`stamp.shell_dir` and `previous_shell_dir` field reads at `:3176,8058-8200`), `crates/ocx_setup/src/lib.rs:1210,1221`, `crates/ocx_cli/src/command/{add,shell_state,toolchain_env,pull}.rs`.
  - Python helper `test/src/toolchain_fixtures.py`: `STAMP_V2 = "render_stamp.v2.json"` (`:120`, exported in `__all__` at `:61`), `render_stamp_path` selects the file by `payload.get("home") == str(home)` (`:570`) for both versions, docstrings `:117-120,549-557`.
  - Python tests: `test/tests/test_toolchain_render.py` imports `STAMP_V2` (`:52`), asserts the file name text (`:1024-1025`), reads `stamp["v"]`, `["shell_dir"]` (`:1545,1549,1643-1646`), `["previous_shell_dir"]` (`:1725`), `["shell_dir"]` (`:1722`), globs `STAMP_V2` (`:1932,1947`), reads planted `["home"]` (`:2514`); docstrings `:1632-1636`. `test/tests/test_toolchain_activate.py:1581-1582` (`shell_dir`). `test/tests/test_clean.py:331,357,365` (`shell_dir`, `previous_shell_dir`). `test/tests/test_self_update.py:952` (`shell_dir`). Reads of `stamp["scope"]`, `names`, `bin_fingerprint`, `link_fingerprint`, `fingerprint`, `generation` are unchanged keys.
  - Website: `website/src/content/docs/explanation/toolchain-tree.mdx:85-86` (two file names in the marker table), `website/src/content/docs/explanation/toolchain-render.mdx:23` (two file names). The anchor `#toolchain-stamp` (`toolchain-tree.mdx:79`, used by `website/src/data/glossary.json` `learnMore`) stays.
  - Rule file: `.claude/rules/subsystem-file-structure.md:90` (per-project row: file name, `home`, `shell_dir`, `previous_shell_dir`, `shells/<shell_dir>/bin`, "dropped key is a deserialize error"), `:91` (global row file name), `:159` (`shell_dir` and `previous_shell_dir` in the clean sentence). `.claude/rules/subsystem-package-manager.md:152` names `shell_dir` and `previous_shell_dir` too (the `clean` row); it is not on any package list and must change.
- No change needed: `test/src/shell_matrix.py` (its `shell_dir` hits at `:284-286` are a local variable, no stamp read); `test/bench/shell_latency.py` (comments only, about the v1 file); `test/doc_scripts/user-guide__bin-mode-render.sh:5` (comment, no file name); `crates/ocx_store/src/launcher_generation.rs:58` (comment); `.claude/skills/docs/references/vocabulary.md:10` (says the v1 file `render_stamp.json` keeps its name, still true); `website/src/data/glossary.json` render-marker entry.
- Generated files: none change. The marker is a state file, not a published document.
- Package list differences: the P2 list lacks `test/tests/test_clean.py` and `test/tests/test_self_update.py` (the package note says they are edited here, their phase 1 owners are done; nothing in the other P2 inputs lists them), `.claude/rules/subsystem-file-structure.md`, `.claude/rules/subsystem-package-manager.md` and `crates/ocx_package_manager/src/activation.rs` (test only). `test/src/shell_matrix.py` is on the list and needs no change.

### Step 1: Rename the marker file and its keys, with the tests that read them
- Files: `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_package_manager/src/tasks/render_toolchain.rs`, `crates/ocx_package_manager/src/activation.rs`, `test/src/toolchain_fixtures.py`, `test/tests/test_toolchain_render.py`, `test/tests/test_toolchain_activate.py`, `test/tests/test_clean.py`, `test/tests/test_self_update.py`
- Red first, Rust: `state_store.rs` test `a_v2_stamp_serialises_exactly_the_ruled_key_set` (new, beside `:1480`): `serde_json::to_value(sample_render_stamp_v2())` object keys equal `{schema_version, toolchain_tree, scope, render_dir_name, previous_render_dir_name, fingerprint, generation, names, bin_fingerprint, link_fingerprint}`; red today because the keys are `v`, `home`, `shell_dir`, `previous_shell_dir`. Also change `v2_stamp_files_sit_beside_the_v1_files_under_their_own_names` (`:1441`) to expect `.../render_marker.json` (red today: `render_stamp.v2.json`), and a new test `a_marker_written_with_the_old_keys_at_the_new_path_reads_as_absent` (old-key JSON written to `store.global_render_stamp_v2_file()` reads `None`; control: the new-key value reads `Some`; red today because the old keys read `Some`).
- Red first, Python: `test/tests/test_toolchain_render.py::test_a_render_writes_the_v2_stamp_naming_the_active_directory_and_no_v1_stamp` (`:1629`): assert `stamp["schema_version"] == 2`, `stamp["render_dir_name"] == active_shell(project.home)` and `set(stamp) == {the ten ruled keys}`; red today because the fixture finds no `render_marker.json` and `stamp is not None` fails. Add `test_an_old_keyed_marker_is_ignored_and_the_next_render_writes_a_new_one` in the same module: seed a file at `state/projects/<key>/render_stamp.v2.json` holding the old key set (copy the keys listed in Facts), run the render, assert `render_marker.json` exists with the new keys and the seeded file is byte-identical; red today because the render reads the seed and writes no `render_marker.json`.
- Change:
  1. `state_store.rs:22` constant value `"render_marker.json"`; fix the comment `:20-21` (an older ocx never reads it) and the doc comment `:173`.
  2. `state_store.rs:179-205`: `#[serde(rename = "schema_version")]` on `v`, `rename = "toolchain_tree"` on `home`, `rename = "render_dir_name"` on `shell_dir`, `rename = "previous_render_dir_name"` on `previous_shell_dir`; rewrite the field doc comments (`:175,186-191,202`) so they name the wire keys.
  3. `state_store.rs:1444-1449` expected paths; `:1487-1499` insert key `"schema_version"` instead of `"v"` (so the control still reads `Some` and the mutated copy reads `None` for the version, not the unknown field).
  4. `render_toolchain.rs:3704` expected file name `"render_marker.json"`.
  5. `activation.rs:4268-4279` `"schema_version": 2` in the `contains` and `replace` strings.
  6. `toolchain_fixtures.py`: rename `STAMP_V2` to `RENDER_MARKER = "render_marker.json"` (`:61,120`) and its two users in `test_toolchain_render.py` (`:52,1024,1932,1947`); `render_stamp_path` matches `payload.get("toolchain_tree" if version == 2 else "home")`; fix docstrings `:117-120,549-557`. Keep the function names `read_render_stamp` and `render_stamp_path` (four modules import them; test-internal).
  7. Python key reads: `test_toolchain_render.py:1545,1549,1643-1646,1722-1726,2514` and docstring `:1632-1636`; `test_toolchain_activate.py:1581-1582`; `test_clean.py:331,357,365`; `test_self_update.py:952`. Use `stamp["schema_version"]`, `["render_dir_name"]`, `["previous_render_dir_name"]`, planted `["toolchain_tree"]`.
- Test: `cargo test -p ocx_store state_store:: && cargo test -p ocx_package_manager render_toolchain::a_render_touches_nothing activation::v2_stamp && cd test && uv run pytest tests/test_toolchain_render.py tests/test_clean.py tests/test_toolchain_activate.py tests/test_self_update.py -k "stamp or marker or previous or shell_dir or retire or hand_off or planted or copied" -v` (the Python run needs a rebuilt `ocx`; a worker should run the four modules whole once before the commit and say so).
- Commit subject: `refactor(state): the render marker file is render_marker.json with schema_version, toolchain_tree, render_dir_name and previous_render_dir_name keys`

### Step 2: Name the new file in the explanation pages
- Files: `website/src/content/docs/explanation/toolchain-tree.mdx`, `website/src/content/docs/explanation/toolchain-render.mdx`
- Red first: a check, not a test file: `rg -n 'render_stamp\.v2' website/src/content/docs` finds `toolchain-tree.mdx:85-86` and `toolchain-render.mdx:23` today and must find nothing after. No website test reads these pages (`website/package.json:9` lists only plugin, script, glossary, product-name and shell-session tests); the glossary test (`cd website && node --test tests/glossary.test.mjs`) is the narrow guard that avoid forms stay out.
- Change: replace the two file names in the table (`toolchain-tree.mdx:85-86`) and the sentence at `toolchain-render.mdx:23` with `render_marker.json`; keep the anchor and the word "marker".
- Test: `rg -n 'render_stamp\.v2' website/src/content/docs` prints nothing, then `cd website && node --test tests/glossary.test.mjs`
- Commit subject: `docs: the render marker pages name render_marker.json`

### Step 3: Bring the rule files to the new names
- Files: `.claude/rules/subsystem-file-structure.md`, `.claude/rules/subsystem-package-manager.md`
- Red first: `rg -n 'render_stamp\.v2|shell_dir|previous_shell_dir' .claude/rules` finds `subsystem-file-structure.md:90,91,159` and `subsystem-package-manager.md:152` today and must find none of the old names after; `task claude:tests` (the catalog drift test) stays green.
- Change: `subsystem-file-structure.md:90` rewrite the row (file `render_marker.json`, keys `toolchain_tree`, `render_dir_name`, `previous_render_dir_name`, `schema_version`; "marker" for "stamp" in the row title, keep `RenderStampV2` as the Rust name); `:91` file name; `:159` and `subsystem-package-manager.md:152` say the marker's `render_dir_name` and `previous_render_dir_name`. Keep the v1 sentence (`render_stamp.json` read by the gate, never written).
- Test: `task claude:tests`
- Commit subject: `chore: the file-structure and package-manager rules name the render marker file and its keys`

### Already done in phase 1
- The report key `ShellStateReport.toolchain_tree` (row a044) landed; the fixtures already read `payload["toolchain_tree"]` (`test/src/toolchain_fixtures.py:536-545`) and `test_toolchain_activate.py:1149` reads `state["toolchain_tree"]`. The marker key must match it and does by choice of name; nothing else of this package was done.

### Outside the file set
- No generated file changes (no schema golden, SDK golden, `ledger.toml`, reference page or `detail_rows.txt`), so the integration step regenerates nothing for WS2.
- `test_clean.py` and `test_self_update.py`: edited here for the stamp-key reads only; no other P2 input lists them. Propose WS2 as sole owner in phase 2.
- `.claude/skills/docs/references/vocabulary.md:10` is owned by the docs packages; its sentence about `render_stamp.json` stays true (v1 file).

### Reversed decisions
- `crates/ocx_store/src/file_structure/state_store.rs:20-21`: "A second file beside the v1 stamp, so an older ocx never reads a stamp it does not understand" stays true for the new name (still differs from `render_stamp.json`); reword to say `render_marker.json`.
- `state_store.rs:175` and `.claude/rules/subsystem-file-structure.md:90`: "`shell_dir` and `previous_shell_dir` are the two render directories `ocx clean` keeps" and "Carries `home` ... `shell_dir`" become the new wire keys.
- `test/tests/test_toolchain_render.py:1025`, `crates/ocx_package_manager/src/tasks/render_toolchain.rs:3704`, `activation.rs:4272`: tests that pin the file name or the `v` key; rewritten in step 1.

### Risks
- Python acceptance depends on a rebuilt `ocx` binary; step 1 changes Rust and Python in one commit so no commit pairs a new binary with old key reads. Editing `test/src/toolchain_fixtures.py` is a `//test:suite_inputs` edit and re-runs every Bazel acceptance target (AGENTS.md Bazel paragraph); `task bazel:test:accept` cost is not measured here.
- The seeded old-file test relies on `ocx pull` or the `locked_project` fixture rendering with a pre-seeded stale file beside it; whether the fixture lets a test seed before the first render is not established (the worker may seed after the first render and delete `render_marker.json`, which checks the same behaviour).
- Whether a v0.6.8 binary wrote `render_stamp.v2.json` at all is not established; the ADR table says "discarded and rebuilt" either way, and the v1 file keeps working through the prompt gate.
- A strict `deny_unknown_fields` check means the `schema_version` insert in the `state_store.rs:1487` test must use the new key, or the control assertion at `:1490` fails first.
- Windows behaviour is proven by CI only; nothing here is platform-specific.

## IDX-GOLDEN: JsonSchema derives on the index wire types and a new golden kind `index`

### Facts
- Both listed files exist at 7508900e3. `crates/ocx_index/src/wire.rs` holds the four wire types: `IndexFormatConfig` (line 52, derives `Deserialize, Serialize`), `IndexRoot` (73, `Deserialize` only), `RootTag` (100, `Deserialize` only), `YankMarker` (131) and `CatalogDocument` (145, `Deserialize, Serialize`). `CatalogIndex` (142) is a `BTreeMap<String, String>` alias. None derives `JsonSchema`, and `crates/ocx_index/Cargo.toml` has no `schemars` line.
- Field types that need an explicit schema: `CatalogDocument.expires` (wire.rs:154-157) is `Option<chrono::DateTime<Utc>>` read through `serde(with = "expires_rfc3339")`; schemars has no chrono impl without its `chrono04` feature, and the workspace pins `schemars = "1.2.3"` with no features (Cargo.toml:301). It needs `#[schemars(with = "Option<String>")]`. `IndexRoot.publishers` (wire.rs:90) is `Option<serde_json::Value>` with a custom reader; `RootTag.ephemeral` (110) is a `bool` with a lenient reader. `ocx_oci::Digest` already implements `JsonSchema` (crates/ocx_oci/src/digest.rs:253).
- The v0.6.8 wire keys (read with `git show v0.6.8:crates/ocx_index/src/wire.rs`) are the same as today's except one: `CatalogDocument.expires_at` is new since v0.6.8 (commit 7efde5d8d renamed it from `expires`, phase 1). Config keys: `format_version`, `name_segments`. Root keys: `repository`, `tags`, `status`, `deprecated_message`, `superseded_by`, `publishers`. Tag keys: `content`, `yanked`, `ephemeral`. Yank marker keys: `reason`, `at`. Catalog keys: `format_version`, `packages`.
- How a kind is registered today, using `vendor-manifest` and golden-only `cli`/`cli-schema` as the models:
  - `crates/ocx_schema/src/lib.rs`: version macros (lines 15-54), `schema_for` match arms (86-139, `vendor-manifest` at 130, `cli-schema` at 138), `Shape` enum (146-), `generate_schema` (172-), the cross-crate version guard test `id_versions_equal_the_versions_their_owners_declare` (239-252), kind list in the doc comment (82-85).
  - `crates/ocx_schema/src/main.rs:23`: the unknown-kind message names "Published: ..." and "Golden only: cli, cli-schema".
  - `crates/ocx_schema/tests/golden_schemas.rs:85-100`: the `golden_tests!` list, one row per kind; the golden file is `tests/golden/<kind>.json`.
  - `crates/ocx_schema/tests/schema_outputs.rs:615-628`: the list of kinds whose binary output carries its `$id`; `cli-schema` is listed there at 627.
  - `crates/ocx_schema/BUILD.bazel:28-30`: the `golden` filegroup is a glob over `tests/golden/*.json`, so a new golden is picked up with no edit. The `schemas` genrule (BUILD.bazel:~79-105), `website/schema.taskfile.yml:44`, `website/tests/schemas-index.test.mjs:30-42` and `reference/machine-interface.md` list only the 11 PUBLISHED kinds; `cli` and `cli-schema` are not in them.
  - `crates/ocx_schema/contract/contract.toml`: one `[[schema]]` row per classed golden (rows end at `patch.json`, line ~113). `test/lint/test_contract_baseline.py:612-628` (`class_problems`) reds on a golden without a row, except stems in `UNCLASSED` (line 38).
  - `taskfiles/contract.taskfile.yml`: `contract:rotate` copies every `*.json` the tag carries under `tests/golden/` into `baseline/`, so an `index.json` golden is baselined at the next rotation with no edit. `test_contract_baseline.py:144-171` accepts a baseline that lacks a golden the gate does not read.
- The Rust compat gate reads goldens by explicit name (`crates/ocx_sdkgen/src/lib.rs:92-132`, `compat_gate.rs`, `contract_lint.rs:110`); it does not read `index.json` and needs no change. The SDK generator embeds only reports, errors, cli (`crates/ocx_sdkgen/src/main.rs:13-15`). `crates/ocx_sdkgen/BUILD.bazel:36,53` use the golden filegroup, so the new file is a data input only.
- Decision for the kind (design is decided; this fixes the open points): one kind `index`, golden-only like `cli-schema` (not published on the website, no genrule row). Its root is one small wrapper struct in `crates/ocx_schema/src/document.rs` with three fields (`config: IndexFormatConfig`, `catalog: CatalogDocument`, `root: IndexRoot`) deriving only `JsonSchema`, so `$defs` carries every wire type. Shape `Shape::Deserialized` (ocx never serializes `IndexRoot`; readers accept `null` for optional keys). `$id` is `https://ocx.sh/schemas/index/v1.json`, version macro `index_version!() = 1`, pinned to `ocx_index::SUPPORTED_FORMAT_VERSION` in the guard test. The dispatch object (`p/<pkg>/o/<algo>/<hex>.json`) is a raw OCI image index, not a type in wire.rs, so the kind does not model it.
- Class row for `contract.toml`: `document = "index"`, `tool = "ocx"`, `direction = "both"`, `class = "wire"`, `role = "other"`, `reader = "tolerant"` (same as `patch.json`, lines ~104-113; no `source_format`, the default is json). The wire readers have no `deny_unknown_fields` (wire.rs:72), so `tolerant` is the true reader.
- Crate edge: `ocx_schema` does not depend on `ocx_index` today (`crates/ocx_schema/Cargo.toml`; `scripts/crate_map.toml:116`). Adding the edge needs four synchronized edits: `crates/ocx_schema/Cargo.toml`, `scripts/crate_map.toml:116`, the deliberate second copy `ADR_MAP` row `"ocx_schema"` in `crates/ocx_test_support/tests/workspace_structure.rs` (around line 427; test `crate_map_toml_matches_rust_table` at 450 and the edge check near 602 red on a mismatch), and the table row in `.claude/rules/arch-principles.md:40`.

### Step 1: Derive JsonSchema on the index wire and add the `index` kind
- Files: `crates/ocx_index/Cargo.toml`, `crates/ocx_index/src/wire.rs`, `crates/ocx_schema/Cargo.toml`, `crates/ocx_schema/src/document.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/main.rs`, `crates/ocx_schema/tests/golden_schemas.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `scripts/crate_map.toml`, `crates/ocx_test_support/tests/workspace_structure.rs`, `.claude/rules/arch-principles.md`
- Red first: `crates/ocx_schema/tests/golden_schemas.rs::index_schema_matches_golden`: `assert_matches_golden("index")` calls `schema_for("index")` and expects `Some`; red today because the `schema_for` match has no `index` arm, so it panics with `schema_for("index") returned None`. Add also `crates/ocx_schema/src/lib.rs` test `index_schema_keeps_the_v0_6_8_wire_keys`: the property names of `$defs/IndexFormatConfig`, `IndexRoot`, `RootTag`, `YankMarker`, `CatalogDocument` equal the v0.6.8 sets listed in Facts plus `expires_at` on the catalog; red today because `schema_for("index")` is `None`. Third red: `schema_outputs.rs::every_schema_kind_the_binary_prints_carries_its_canonical_id` with the new row `("index", "https://ocx.sh/schemas/index/v1.json")`; red because the binary exits 1 for an unknown kind.
- Change:
  1. `crates/ocx_index/Cargo.toml`: add `schemars.workspace = true` (comment why: the wire types describe themselves for the `index` golden).
  2. `wire.rs`: add `schemars::JsonSchema` to the derives at lines 52, 73, 100, 131, 145. Add `#[schemars(with = "Option<String>")]` on `CatalogDocument.expires` (lines 150-157) with a one-line why. Leave field order, serde attributes and the doc text of `IndexRoot` ("derives `Deserialize` only", wire.rs:211) true for serde; adjust that doc sentence if it now misleads.
  3. `crates/ocx_schema/Cargo.toml`: add `ocx_index.workspace = true`. `scripts/crate_map.toml:116`, the `ADR_MAP` row in `workspace_structure.rs`, and `arch-principles.md:40`: add `ocx_index` to the `ocx_schema` row (same commit, or `deps_direction` reds).
  4. `document.rs`: add the wrapper struct (title "OCX index wire", doc comment names the three documents and that the dispatch object is not modelled); update the module doc (lines 3-7), which says "the two version-2 documents".
  5. `lib.rs`: add `index_version!` (value 1), an `INDEX_ID` const via `schema_id!`, the arm `"index" => Some(generate_schema::<document::IndexWire>(INDEX_ID, None, Shape::Deserialized))`, the kind in the doc comment at 82-85, the equality in the guard test (`index_version!() as u64 == ocx_index::SUPPORTED_FORMAT_VERSION`), and the key-set test above.
  6. `main.rs:23`: add `index` to "Golden only".
  7. `golden_schemas.rs`: row `index_schema_matches_golden => "index"`. `schema_outputs.rs`: the `$id` row.
  8. Generated file: `crates/ocx_schema/tests/golden/index.json` (new). Generate locally with `cargo run -p ocx_schema -- index > crates/ocx_schema/tests/golden/index.json` to run the golden test, then delete it before the commit; integration regenerates it once (plan section 7). `Cargo.lock` also changes (`ocx_index` gains `schemars`, `ocx_schema` gains `ocx_index`); it is a generated file, leave it to integration unless the build refuses `--locked`.
- Test: `cargo test -p ocx_schema --test golden_schemas --test schema_outputs index && cargo test -p ocx_schema --lib index && cargo test -p ocx_test_support --test workspace_structure crate_map`
- Commit subject: `feat(schema): the index wire gets a JSON Schema golden, so the 0.7.0 tag baselines it`

### Step 2: Classify the golden and fix the sweeps that read the golden directory
- Files: `crates/ocx_schema/contract/contract.toml`, `crates/ocx_schema/contract/KNOWN-MISSES.md`, `test/lint/test_contract_baseline.py`, `test/lint/test_schema_served_paths.py`, `.claude/rules/subsystem-interface-contract.md`
- Red first: `test/lint/test_contract_baseline.py::test_every_golden_has_a_class_row`: `class_problems(PROJECT_ROOT) == []`; red once `tests/golden/index.json` exists (generate it locally as in step 1) because no `[[schema]]` row names it. Second: `test/lint/test_schema_served_paths.py::test_goldens_name_eleven_paths`: `len(_id_paths()) == 11`; red with the golden present (12 paths) and because `bazel_outs`/taskfile sets would not match. Third: after the row is added, `test_a_golden_without_a_class_row_is_red` goes red on its own, because its example name `index.json` (line 644) now has a row, so `len(problems) == 1` fails (0 problems).
- Change:
  1. `contract.toml`: append the `index` row (Facts). Header comment (lines 1-4) stays true.
  2. `test_contract_baseline.py:644-647`: rename the planted unclassed file to a name that stays unclassed (for example `unclassed.json`) and the assertion text to match.
  3. `test_schema_served_paths.py:22`: add `"index"` to the not-served tuple; fix the module doc (line 5) and the test name/body of `test_goldens_name_eleven_paths` only if the count text misleads (the count stays 11 once `index` is skipped).
  4. `KNOWN-MISSES.md:6`: replace the "Index wire. The index format is not a golden document. Neither lane reads it." bullet by the true statement: the wire is a golden (`index.json`) the tag baselines, no gate reads it, so a break of its keys, an unchanged-key meaning change, or the dispatch object is still unguarded.
  5. `subsystem-interface-contract.md` counterpart table (around line 60): add a row for the index wire types (`crates/ocx_index/src/wire.rs`) held by the `index.json` golden byte test.
- Test: `cd test && uv run pytest lint/test_contract_baseline.py lint/test_schema_served_paths.py -q -p no:cacheprovider` (with the step 1 golden generated locally, restored before the commit)
- Commit subject: `chore(contract): classify the index wire golden and state it in the known misses`

### Already done in phase 1
- The signed catalog member is `expires_at` since commit 7efde5d8d (wire.rs:154, `rename = "expires_at"`); the reader copy in `ocx_sign` and the writer are renamed with it. The golden will carry `expires_at`; nothing to rename here.
- The contract class table, `KNOWN-MISSES.md`, the rotation task that baselines every golden, and the rotation lint exist since phase 0 (`contract.toml`, `taskfiles/contract.taskfile.yml`, `test/lint/test_contract_baseline.py`). Rotation needs no edit for the new golden.

### Outside the file set
- `crates/ocx_schema/tests/golden/index.json`: new generated golden; integration generates it once. Workers generate it locally to run checks and delete it before the commit.
- `Cargo.lock`: generated, integration owns it.
- `crates/ocx_schema/contract/baseline/`: only the rotation commit after the tag touches it. `ledger.toml`: no entry (nothing breaks; the golden is new).
- Not changed: `crates/ocx_schema/BUILD.bazel` (glob covers the golden; genrule stays at 11 published kinds), `website/schema.taskfile.yml`, `website/tests/schemas-index.test.mjs`, `reference/machine-interface.md` (golden-only kind, like `cli-schema`), `crates/ocx_sdkgen/**`, `crates/ocx_index/BUILD.bazel` (`all_crate_deps` follows Cargo.toml).
- Shared files other packages may also edit (not established which do): `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/tests/golden_schemas.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_schema/contract/contract.toml`, `KNOWN-MISSES.md` (REPORT-INT empties waiver files), `test/lint/test_contract_baseline.py`. Union-merge by hand; append-only rows.

### Reversed decisions
- `KNOWN-MISSES.md:6`: "The index format is not a golden document. Neither lane reads it." becomes "The index wire is a golden the tag baselines; no gate reads it" (step 2).
- The design text for the gate area (design-gate-architecture) said "index wire (no schema exists: ocx_index wire.rs has no JsonSchema derive)" and recommended deferral; the plan row IDX-GOLDEN overrides it. No repository file pins that sentence.
- `test/lint/test_contract_baseline.py:644`: the example `index.json` as an unclassed golden is rewritten (step 2).
- `crates/ocx_schema/src/document.rs:3` module doc ("the two version-2 documents") is rewritten (step 1).

### Risks
- Not established: how schemars 1.2.3 renders `CatalogDocument.expires` and `IndexRoot.publishers` once derived (the derive source treats `serde(with)` as not copied; the `schemars(with = ...)` override is the stated way). The first golden run decides; the key-set test guards the keys only, not these two types.
- Not established: whether the later script lane (`schema_lint.py`, `schema_diff.py` under `.claude/skills/cli-json-reference/checks`, not wired in any taskfile at 7508900e3) objects to `class = "wire"` with `reader = "tolerant"`; that script treats `wire` as a strict, writer class (schema_lint.py:246-248). The row mirrors `patch.json`.
- The golden-only `$id` `https://ocx.sh/schemas/index/v1.json` is not served, as for `cli-schema`. Publishing it would add website, genrule, taskfile and machine-interface edits and change the `11` count in `test_schema_served_paths.py`; out of scope here.
- `ocx_schema` gains an ecosystem-crate dependency; `ocx_index` gains `schemars`. Four tables must agree (Cargo.toml, crate_map.toml, ADR_MAP, arch-principles) or `workspace_structure` reds.
- Hand-written key sets in the new tests copy the v0.6.8 file; if the wire gains a key before the tag, both the golden and that test change in the same commit.
- Dependencies on other phase 2 packages: none. Soft: WS4 (phase 1, landed) fixed `expires_at`; no phase 2 package is established to rename a wire key.

## REPORT-INT: Report integration: semantic-row guard and waiver cleanup

### Facts
- Both listed paths exist at 7508900e3. `crates/ocx_sdkgen/tests/compat_gate.rs` has 769 lines; its live test is `the_live_goldens_hold_against_the_baseline_and_the_ledger` (line 693). It loads `contract/ledger.toml` and `contract/baseline/`, and returns early only if `baseline/` is absent. The baseline exists (`crates/ocx_schema/contract/baseline/{cli,errors,reports}.json`, `RELEASE`).
- `crates/ocx_schema/contract/waivers/` holds 12 files (F1 to F9, F10a, F10b, F11), each 12 bytes, each exactly `waiver = []`. Commit bea7e5bc7 set every ceiling to zero.
- Waiver readers: `crates/ocx_sdkgen/tests/contract_lint.rs:73-91` (`waiver_files`) already treats a missing directory as no waivers ("git drops an emptied `waivers/`"), so deleting the files breaks no reader. `CEILING` (lines ~14-30) lists all 12 areas at 0. `lint::parse_waivers` and `lint::reconcile` (`crates/ocx_sdkgen/src/lint.rs:1270,1303`) stay: the mechanism stays, only the empty files go. No test, script, workflow or Bazel file names an individual waiver file. `crates/ocx_schema/BUILD.bazel:37-41` globs `contract/**`, so deletion needs no Bazel edit.
- Texts that name the mechanism and stay true: `crates/ocx_sdkgen/README.md:19`, `.claude/rules/subsystem-interface-contract.md:62`.
- Ledger shape (`crates/ocx_sdkgen/src/compat.rs:1020-1075`): `EntryRule` is `Code`, `Doc` or `Semantic`. `Doc` and `Semantic` speak only to `D01` (description changed) (`compat.rs:1047-1050`). A `Semantic` row is never stale (`compat.rs:1224`) and bumps the version like a B-code row; a `Doc` row bumps nothing (`compat.rs:1252`). A `$ref` or type change at a pointer already emits `B04` (`compat.rs:259,276,283,333`), and a `doc` row cannot acknowledge it, so the gate already refuses that case.
- The real gap: a key that keeps its name and its `$ref` but changes meaning shows only as `D01`. A `doc` row there passes, and bumps nothing. Live example: `InstallEntry.identifier` is `{"$ref": "#/$defs/PackageRef"}` in baseline and golden; only the description differs (ledger.toml:1908-1911, rule `semantic`). Swapping that row to `doc` leaves the gate green today, because the `Installs` root is bumped by its B02 row at `/$defs/InstallsRoot/properties/packages` (ledger.toml:1903-1906).
- Ledger counts (reports plus cli, computed with python3): 292 rows; 87 `doc`, 43 `semantic`. Reports `semantic` rows on a pointer that exists in baseline and golden with equal structure (name kept, meaning changed), 13 today: `AttestationReportSweptTag.kind`, `ChainOut.role`, `ConfigUpdateDataRoot.drift`, `DependencyNode.identifier`, `EnvStateReport.relaxing_policy`, `FlatDependency.identifier`, `SelfSetupDataRoot.extra_ca_certs`, `SignatureReportSweptTag.kind`, `SignedPlatformReport.kind`, `TagsRoot.items`, `AttestationReport.identifier`, `SignatureReport.identifier`, `InstallEntry.identifier` (all under `/$defs/<Def>/properties/<key>`).
- Live structural changes at a kept property name (type, `$ref`, `items`, `enum`; 867 shared property pointers read, schema_version `const` excluded): 7. `ClosureDepOut.identifier`, `HookStatus.enabled`, `LockStatus.current`, `ShellStateReportRoot.fingerprint_current` and `VerboseShellStateRoot.fingerprint_current` each have a `semantic` and a `B04` row. `ShellStateReport.fingerprint_current` and `VerboseShellState.fingerprint_current` have no row of their own (the change is acknowledged at the `*Root` def); a guard must read through root defs or match by subject, not by raw def.
- `schema_version` `const` differs at 44 root pointers (version bumps); a walker must skip `/properties/schema_version`.
- J7 text: `.claude/artifacts/adr_interface_freeze.md:200`; plan row `.claude/artifacts/plan_interface_freeze.md:229`; red demonstration `plan_interface_freeze.md:321` ("plant a `doc` row on `InstallEntry.identifier`").
- `crates/ocx_schema/src/reports.rs:472` asserts `roots.len() == 62`. Plan note says INT-2 rechecks it; this package does not touch reports.rs.

### Step 1: Guard that a changed meaning or type carries a semantic or B-code row
- Files: `crates/ocx_sdkgen/tests/compat_gate.rs`
- Red first: `crates/ocx_sdkgen/tests/compat_gate.rs::a_kept_name_with_another_meaning_needs_a_semantic_row`: build base and current report documents from `base_documents()` (line 162) where `/$defs/InstallEntry/properties/identifier` keeps its `$ref` and only the description differs; pass a ledger holding one `EntryRule::Doc` row at that pointer to the new helper `rows_missing_for_changed_meaning(base, current, ledger)`; assert it returns that pointer. Same file, `a_type_change_needs_a_semantic_or_b_code_row`: base `identifier` `$ref` `PackageRef`, current `$ref` a second def; a `Doc` row returns the pointer, a `Semantic` row and a `B04` row return nothing. Red today because the helper does not exist (compile error); once written, the two fixtures prove red and green on inputs the test controls. Also add the live test `the_live_ledger_names_every_kept_name_meaning_change` (red demonstration: change `rule = "semantic"` to `"doc"` on ledger.toml:1910 locally, see it red, restore).
- Change:
  1. Add a const `KEPT_NAME_NEW_MEANING: &[&str]` in the test file with the 13 reports pointers listed in Facts (the owner-recorded J7 list; only a hand list can say "another meaning").
  2. Add helper `rows_missing_for_changed_meaning(base: &Value, current: &Value, ledger: &[LedgerEntry]) -> Vec<String>`: (a) every pointer of the const that exists in both documents needs a `reports` ledger row with `EntryRule::Semantic`; (b) walk `$defs/*/properties/*` present in both documents, compare `type`, `$ref`, `items`, `enum`, `anyOf`, `oneOf` after dropping `description` and `title`; where they differ (skipping `/properties/schema_version`) a row at that pointer, or at the enclosing `*Root` def, must be `Semantic` or `Code(_)`, never `Doc`.
  3. Add the three tests above, in the style of `a_property_dropped_from_the_live_reports_golden_is_found` (line 227). The live test reads `ledger.toml` as line 695 does and compares baseline against `crates/ocx_schema/tests/golden/reports.json`.
  4. One-sided check only: the const must be covered by `semantic` rows, but a new `semantic` row elsewhere need not be in the const. This keeps other phase 2 packages (S1, CLI-JSON) free to add rows.
- Test: `cargo test -p ocx_sdkgen --test compat_gate`
- Commit subject: `test(contract): a kept report key with another meaning or type needs a semantic or B-code ledger row`

### Step 2: Delete the empty waiver files
- Files: `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_schema/contract/waivers/F1.toml`, `F2.toml`, `F3.toml`, `F4.toml`, `F5.toml`, `F6.toml`, `F7.toml`, `F8.toml`, `F9.toml`, `F10a.toml`, `F10b.toml`, `F11.toml` (same directory)
- Red first: `crates/ocx_sdkgen/tests/contract_lint.rs::a_waiver_file_holds_at_least_one_row`: `for (area, rows) in waiver_files() { assert!(!rows.is_empty(), "waivers/{area}.toml holds no row; delete the file") }`. Red today because all 12 files parse to `[]`. Green once the 12 files are removed (`waiver_files` returns an empty list for a missing directory, `contract_lint.rs:76-80`).
- Change:
  1. Add the test next to `waivers_never_exceed_their_seeded_ceiling` (contract_lint.rs:167).
  2. `git rm` the 12 files; git drops the empty directory.
  3. `crates/ocx_sdkgen/README.md:19` and `.claude/rules/subsystem-interface-contract.md:62` need no edit (the mechanism remains, a family file is created when a row is needed).
- Test: `cargo test -p ocx_sdkgen --test contract_lint`
- Commit subject: `chore(contract): delete the twelve empty waiver files`

### Already done in phase 1
- Every waiver ceiling is zero and every file is empty (commit bea7e5bc7; `contract_lint.rs` `CEILING`).
- The ledger already holds the `semantic` rows for the identifier shape change (ledger.toml:1908-1911, 1915-1919 and 11 other kept-name rows).
- `contract_lint.rs` already tolerates a missing `waivers/` directory (line 76-80), so no reader work is left.

### Outside the file set
- `crates/ocx_schema/contract/ledger.toml`, `crates/ocx_schema/tests/golden/*`, `crates/ocx_schema/contract/baseline/*`: this package changes none of them. Other P2 packages (S1: R03 rows, CLI-JSON, STAB-HELP) edit the ledger; integration regenerates it.
- `crates/ocx_schema/src/reports.rs:472` (62 roots): INT-2 owns the recount.
- `crates/ocx_sdkgen/tests/contract_lint.rs` is not on the package list; it is added for Step 2. No other P2 brief known to me edits it; `crates/ocx_sdkgen/tests/compat_gate.rs` may also be touched by S1 (red demonstrations). Propose this package owns both test files for the new tests, S1 adds only its own cases.

### Reversed decisions
- none. (The waiver mechanism and its zero ceilings stay; only the empty files are dropped.)

### Risks
- The plan wording "a type change at one pointer needs a semantic or B-code row" is already enforced by the differ (`B04`) and `speaks_to` (`compat.rs:1047`). Step 1's walker is therefore a second, independent reader; the unique value is the J7 const. Not established: whether the owner wants the const hand list; it is the only way to make the planned `doc` plant on `InstallEntry.identifier` red, since its `$ref` does not change.
- Not established: that the new walker is green on the live goldens at the head. I computed 7 structural differences with python3 and all are covered, but the 2 non-Root `fingerprint_current` defs have no row of their own; the helper must handle them (root-def lookup) or it reds on day one.
- Phase 2 packages that rename keys, add `semantic` rows or change reports goldens can change the 13-pointer list; if a pointer in the const is renamed away, the helper skips it (a pointer missing from either document is not checked). Dependency: run after S1 and CLI-JSON so the const is checked against the final ledger, or accept a one-line const edit at integration.
- Depends on INT-1 (plan list). No other P2 package id is a hard dependency; S1 is a soft one (ledger content, see above).
- Not run: no cargo build or test was run for this brief; the 13 and 7 counts come from a python3 read of the baseline, the golden and the ledger.

## D4: machine-interface.md: always-emitted booleans and counts, stability link

### Facts
- The only listed file exists: `website/src/content/docs/reference/machine-interface.md` (167 lines). Front matter and `<!-- doc_type: reference -->` at lines 1-4. Reference-style links sit in blocks at lines 138-167 (`<!-- schemas -->`, `<!-- commands -->`, `<!-- internal -->` holds only `[changelog]: ../changelog.md` at line 167).
- The roots table (lines 11-20) has the row `Absent means unset` at line 17: "An optional field with no value is left out, and `null` never stands for "unset"...". Nothing in the page says booleans and counts are always emitted (J2). This is the one real content gap.
- The Versions section (lines 29-47) ends with the bullet "What changed in a release is stated in the [changelog][changelog]." at line 47. It has no link to a stability page.
- `website/src/content/docs/stability.md` does not exist at 7508900e3. D1 creates it with `## Release line {#release-line}` (see D1 brief). The link from this page must target `../stability.md#release-line`, written as a reference-style link in the `<!-- internal -->` block like `[changelog]`.
- The code already emits plain booleans and counts. `grep skip_serializing_if` over `crates/ocx_cli/src/api` finds no `is_false` or `is_zero` skip. The ledger rows at `crates/ocx_schema/contract/ledger.toml:777` (`drift`), `:938` (`replay_counts`), `:952` (`certificate_count`) state "always present". Plan section 4 correction 9 (plan lines 108-109) and ADR "Always rules" (`.claude/artifacts/adr_interface_freeze.md:163`) give the wording: booleans and counts always emitted, other unset keys omitted never `null`, a field with a third state becomes an enum, empty lists stay omitted. `keep_build_count` is always emitted and 0 means every build is selected (ADR line 164); that is a command-reference fact, not needed on this page.
- The dry-run rule is already on the page: line 58 "A dry run is a `status` value, not a separate flag in the document".
- Readers of this page: `test/lint/test_schema_served_paths.py:71-92` (`test_machine_interface_page_links_equal_id_paths`: the `[schema-*]` link definitions must equal the served id paths); `test/lint/test_docs_quality_gate.py` (declaration comment, sentence length, explicit anchors on cross-linked headings; `test_the_docs_tree_holds_no_finding` at line 138); `test/lint/test_reference_shape.py` (reads every `doc_type: reference` page; no reference to this file by name); `website/tests/old-urls.test.mjs` and `glossary.test.mjs` scan hand-written prose (not read in detail). No acceptance module under `test/tests` reads the page (grep of `test/tests`, `website/tests`, `scripts`, `.claude/rules` for `machine-interface` finds only `taskfiles` text in `.claude/rules/subsystem-taskfiles.md:23`, which does not need a change).

### Step 1: State that booleans and counts are always emitted and link the stability policy
- Files: `website/src/content/docs/reference/machine-interface.md`, `test/lint/test_machine_interface_page.py` (new)
- Red first: `test/lint/test_machine_interface_page.py::test_roots_table_says_booleans_and_counts_are_always_emitted`: reads the page and asserts that the roots table has a row whose first cell is `Booleans and counts are always emitted` and that the `Absent means unset` row text begins "Any other optional field". Red today because line 17 has no such row. Second case `test_versions_section_links_the_stability_page`: asserts the page contains a link definition `[stability]: ../stability.md#release-line` and that the Versions section (between `## Versions` and `## Open Values`) uses `[stability]`. Red today because no such definition exists.
- Change:
  1. Insert a roots-table row after line 16 (`A list root ...`) before `Absent means unset`: `| Booleans and counts are always emitted | A flag is `true` or `false` and a count is a number, even when it is false or zero. A field with a third state is an enum, and an empty list is left out |`. Keep every sentence at most 25 words.
  2. Line 17: change "An optional field with no value is left out" to "Any other optional field with no value is left out"; keep the rest of the cell (publisher JSON may contain `null`).
  3. Versions section, after line 47: add a bullet "How long a version stays, and when a break may ship, is set by the [stability policy][stability]." Do not restate release-line facts (the pins stay in the ADR and the rule file).
  4. `<!-- internal -->` block at line 166 (`[changelog]` is line 167): add `[stability]: ../stability.md#release-line` above `[changelog]`.
  5. Do not touch the `error.retryable` row (line 100 and the example at line 86) or the `[schema-*]` blocks; both are already correct (see "Already done").
- Test: `cd test && uv run pytest lint/test_machine_interface_page.py lint/test_schema_served_paths.py::test_machine_interface_page_links_equal_id_paths lint/test_docs_quality_gate.py::test_the_docs_tree_holds_no_finding -q`
- Commit subject: `docs(machine-interface): booleans and counts are always emitted and the page links the stability policy`

### Already done in phase 1
- J1 `retryable`: the error document example (`website/src/content/docs/reference/machine-interface.md:79-90`) shows `"schema_version": 2` and `"retryable": false`; the field table row at line 100 says "Always present. True exactly when `error.kind` is `temp_fail`". It matches `retryable()` in `crates/ocx_cli/src/error_document.rs:106-108` (kind equals `TempFail`, detail ignored). Commits 514157fa5 and 830528d68 did this. The plan's inverted `grep -c retryable` check is already met.
- J12 schema ids: link definitions `[schema-config-v2]` (`config/v2.json`) and `[schema-patch-v2]` (`patch/v2.json`) exist at lines 147 and 152, and `[schema-errors]` points at `errors/v2.json` (line 145). Commit 6f98aea94 did this and `test_schema_served_paths.py` pins them. No `config-v2/v1` text remains in the page; the plan's old red grep is obsolete.
- J2 in code: always-emitted booleans and counts landed with the phase 1 report renames (ledger rows above); only the page sentence is missing.

### Outside the file set
- `website/src/content/docs/stability.md`: D1 creates it. This step's link target needs it; see Risks.
- `website/src/content/docs/reference/command-line/index.md`, `exit-codes.md`, the schema goldens, the SDK golden, `ledger.toml`, `detail_rows.txt`: generated, integration regenerates. This page change alters none of them.
- `test/lint/test_machine_interface_page.py` is not on the package list but is needed for a red-first check. No other package edits it; D4 owns it. If the planner prefers no new file, the same two assertions can sit in a new case appended to `test/lint/test_schema_served_paths.py`, which no other P2 package is known to edit (not established).

### Reversed decisions
- none. The page line 17 rule "an optional field with no value is left out" is narrowed, not reversed: it now applies to keys other than booleans and counts. `.claude/rules/subsystem-interface-contract.md:31` (IC-04) says the same unqualified rule; D7 (phase 4) owns that rule file, so D4 does not edit it.

### Risks
- Dead link until D1 lands: `../stability.md#release-line` fails `task website:lint:links` (lychee) and the build if D4 commits before D1. Run D4 after D1 (the plan lists D4 after D1).
- The variant in the input lists S1, F3 and B6 as dependencies for a later phase; at the head only D1 matters. Not established whether D1 keeps the anchor id `release-line` (the D1 brief fixes it).
- Whether `test_docs_quality_gate.py::test_the_docs_tree_holds_no_finding` passes on the whole tree today was not run (no test execution allowed here).
- The glossary auto-linker may link "enum" or other terms in the new row; not established whether any avoid-form check in `website/tests/glossary.test.mjs` flags the new wording. Run that test in review.

## D8: CLI subsystem rules follow the CLI and environment fixes

### Facts
- All four files exist at 7508900e3: `.claude/rules/subsystem-cli-commands.md` (291 lines), `.claude/rules/subsystem-cli.md` (272), `.claude/rules/subsystem-cli-api.md` (138), `.claude/rules/quality-cli-help.md` (102). The work is rule text only; no code, test, golden or generated file changes. The list uses the plan's file set (four files); the risk-first variant (three files, P6) is superseded.
- Phase 1 already edited part of this text (commit 8ca49e1e1 and the follow-ups 973453474, 3b5b79b38, 239430eae, 384729858). Remaining gaps are listed per file below; what is done is under "Already done in phase 1".
- Code truth the text must match (all at the head):
  - Global flags: `--remote` (`context_options.rs:61`), `--offline` (:72), `--frozen` (:85), `-q/--quiet` (:96), `--color` (:156), `--format` and `--json` (`crates/ocx_console/src/options/format.rs:15,21`) carry `global = true`. Root-only: `-c/--config` (:22), `--project` (:34), `-g/--global` (:48), `--jobs` (:109), `--index` (:122), `--blob-dir` (:133), `--blob-cache-dir` (:140), `-l/--log-level` (:148). Reason, in code at :21, :47, :147 and :501: a global argument copies its short letter into every subcommand, and `-c` was `--cascade`, `-l` was `--compression-level`, `-g` is `--group` (ARGS-EVO-05). `package exec` ends its own flags at `--`, so `-q`, `--json` and `--format` after it reach the child (plan_interface_freeze_p1.md C-009).
  - No colour in JSON: `ContextOptions::build_api` (`context_options.rs:252-259`) colours stdout JSON only for an explicit `--color always`.
  - Tombstones: `crates/ocx_cli/src/command/removed.rs:37-53` holds 12 rows (3 commands: `run`, `package describe`, `package info`; 9 flags). `App::run` checks them before the clap parse and before plugin dispatch (`crates/ocx_cli/src/app.rs:103-115`): exit 64, stderr `error: <old> was removed in 0.7.0` then `help: use ...`, error document slug `removed_spelling` (`app/refusal.rs:138`, `exit/detail_rows.txt:469`) in JSON mode. The doc comment at `removed.rs:36` says "Permanent: a row stays at least two releases".
  - Deprecated: `command/deprecated.rs` is the open-window table (`REMOVAL` is 1.0.0 at :17); its hidden spellings are `login --verify` and `--no-verify` (`deprecated.rs:248,264` hide them). Nothing in the tree is listed-and-deprecated, so no help line starts with `(Deprecated: use NEW)` today. ADR row 10 (`adr_interface_freeze.md:85`): "Alias life: removed at 1.0.0, then a tombstone".
  - Plugin dispatch: `app/plugin_dispatch.rs:63-69` searches absolute `PATH` entries only (`absolute_search_path` :95); `unknown_subcommand_message` (:130) puts "did you mean '<built-in>'?" (edit distance 2 at most, `nearest_builtin` :105) before the install hint; a name with a separator or empty is refused (:117). Not found is `UsageError`, exit 64.
  - Stability: `command/stability.rs:26-30` is a stub returning `Stable` for every leaf; STAB-HELP fills the rows (6 experimental, 3 internal) and the `(experimental)` prefix. ADR: no runtime opt-in; the level is a label in help, `cli.json` and the docs (`adr_interface_freeze.md:186`).
  - `cli.json` today has `deprecated` and `retired` (`crates/ocx_schema/src/cli.rs:35,48`) but no `removed` field yet (CLI-JSON adds it, ADR C12). `retired` lists env spellings only.
  - `--check` rule: `adr_interface_freeze.md:321` (exit 0 nothing to do, 88 when the plain run would work, else the code of the cause with an error document; never a status at exit 0). Owner rulings of 2026-12-13: an unreadable successor of `config upgrade` and of `config update` fails by cause in both modes (SUCC package, `p2-briefs/SUCC.md`).
- Rule-file readers: `.claude/tests/test_ai_config.py` class `TestSubsystemCliCommandsTableCoverage` (:2111) parses the Command Summary table cells of `subsystem-cli-commands.md`, so row heads must keep their shape; the "Quality Gate" canonical sentence test (:3205-3234) requires the sentence at `subsystem-cli.md:270+` unchanged; `test/lint/test_deprecated_spellings.py:42` sweeps `.claude/rules` (only `.claude/artifacts`, `.agents`, `.serena` are excluded), so no rule text may write a spelling that `cli.json` lists with status `window` as a live invocation (`login --verify`, `--no-verify`); the present login row already names them inside prose and passes.

#### Edit list per file (anchors at 7508900e3)
- `subsystem-cli-commands.md`:
  - :32 intro: name the root-only list (`--config`, `--project`, `--global`, `--jobs`, `--index`, `--blob-dir`, `--blob-cache-dir`, `-l/--log-level`) and the ARGS-EVO-05 reason (short-letter copy; `-c`, `-l`, `-g` meanings); add that after `package exec`'s `--` the flags belong to the child. Table :34-44 has no rows for `--frozen`, `-q/--quiet`, `--project`, `--config`, `--jobs`; add `--frozen` (`OCX_FROZEN`) and `-q/--quiet` (`OCX_QUIET`) rows with "before or after".
  - :120: "plain usage errors" becomes tombstone: exit 64, `error: ... was removed in 0.7.0` and `help: use 'package description push'`, before plugin lookup.
  - :180 and :182 (`config update`, `config upgrade` rows): one `--check` exit line each (0, 88, else the code of the cause with an error document; `config upgrade` and `config update`, plain and `--check`: an unreadable successor fails by cause, a blocked one exits 82). Add one bullet under "Semantics & Gotchas" (:276) that states the rule once and cites it; `self update --check` (:153) and `lock`/`update`/`upgrade` rows already agree.
  - :214-231 Deleted table: add the 12 0.7.0 removals or a pointer to `cli.json` `removed` (after CLI-JSON lands); say that the 0.7.0 removals answer with a tombstone (exit 64, `removed_spelling`), and the older deletions in the table have no row in `removed.rs` and answer as an unknown subcommand (exit 64). Whether those older deletions shipped in v0.6.8 is not established.
  - :233: "The file exists only while a window is open and is deleted whole when it closes; one is in flight: `login --verify`/`--no-verify`, removed at 1.0.0" becomes: `deprecated.rs` stays until 1.0.0; 1.0.0 removes every spelling in it and each becomes a `removed.rs` row; `removed.rs` is permanent.
  - Optional one line: a bare command group exits 64 and `ocx --version`/`-V` print `ocx <version>` (C-011; `app.rs:349-361`).
- `subsystem-cli.md`:
  - :30 "`ocx shell hook|init|env`: DELETED (handshake §7); tombstones stay valid." is wrong at the head: they have no `removed.rs` row and fail as a clap usage error, exit 64. Reword.
  - :55 `context_options.rs` row: lists "offline, remote, format, color, log-level, --global, --project"; make it "seven global flags (...) and the root-only ones".
  - :148: replace "the global-lenient contract covers *resolution* failures only, not an explicit misconfigured channel" with the strict statement (an invalid public `OCX_*` value or an explicit misconfigured channel exits 78). No other "lenient" text exists in the four files (grep `lenient`: this line only); :36, :127 and :205 already say exit 78.
  - :224-226 Plugin Dispatch: add tombstones checked first (`removed::find` in `App::run`), absolute `PATH` entries only (relative and empty skipped), the nearest built-in suggestion before the install hint, names with a separator refused. Fix "Built-ins always shadow plugins" to keep that and add that a tombstoned spelling never reaches `External`.
  - :174 `--global` paragraph: add one sentence that the other six context flags are global and `--global`, `--config`, `--log-level` are not, with the reason.
  - Module Map (:47-67): add `command/removed.rs`, `command/deprecated.rs`, `command/stability.rs`.
- `subsystem-cli-api.md`:
  - :57-62 "Format authority": add "one `--format` definition (`options::Format`, flattened once); the flags are global, so they also parse after the subcommand; a subcommand never declares its own" and "JSON output holds no ANSI escape unless `--color always` (`build_api`, `context_options.rs:252`)". The authority note at :9 may drop "root" in "root `--format`" or keep it (true: defined on the root, global).
  - :66 "Semantic intent": add a pointer that JSON colour is decided in `build_api`, never in a `Printable`.
  - :125 and :127 are unchanged in fact; check them only.
- `quality-cli-help.md`:
  - :33 area: add a bullet. An experimental command's short help starts with `(experimental)` (the table in `command/stability.rs` and the prefix are kept equal by a STAB-HELP test); an internal command is hidden or labelled in `cli.json` only (not established which; STAB-HELP decides); a deprecated spelling is hidden, and one a framework keeps listed starts with `(Deprecated: use NEW)`; none is listed today. State: no runtime gate exists (ADR ruling).
  - :65 Block list or :73 Warn list: a prefix counts toward the ~70 character short-help limit at :28 and :78 (not established whether STAB-HELP shortens the sentences).
  - :90-91 gate table: add the STAB-HELP test row once its name is known.

### Step 1: State the root flags, tombstones, deprecated.rs life and the check rule in the command and API rules
- Files: `.claude/rules/subsystem-cli-commands.md`, `.claude/rules/subsystem-cli-api.md`
- Red first: shell check in the commit, no test file: `grep -n "plain usage errors" .claude/rules/subsystem-cli-commands.md` prints :120, and `grep -c "ARGS-EVO-05" .claude/rules/subsystem-cli-commands.md` prints 0; red today because the text is the phase 1 text. After the edit the first grep prints nothing and the second prints 1 or more; also `grep -c "deleted whole when it closes" .claude/rules/subsystem-cli-commands.md` goes from 1 to 0.
- Change: 1. Global Flags intro and table (:32-44) as in the edit list. 2. :120 tombstone wording. 3. `--check` exit lines at :180, :182 and one bullet near :276. 4. Deleted table and the Deprecated paragraph (:214-233). 5. `subsystem-cli-api.md` Format authority (:57-62) and :66.
- Test: `! grep -n "plain usage errors\|deleted whole when it closes" .claude/rules/subsystem-cli-commands.md && grep -q ARGS-EVO-05 .claude/rules/subsystem-cli-commands.md && uv run --directory .claude/tests pytest test_ai_config.py -k "SubsystemCliCommandsTableCoverage or Catalog" -q` (the `-k` expression is not run here)
- Commit subject: `chore: the CLI command and API rules state the global root flags, tombstones, the life of deprecated.rs and the --check exit rule`

### Step 2: State plugin dispatch order, strict env text and the help prefixes in the CLI and help rules
- Files: `.claude/rules/subsystem-cli.md`, `.claude/rules/quality-cli-help.md`
- Red first: shell check in the commit: `grep -c "lenient" .claude/rules/subsystem-cli.md` prints 1 today (:148) and 0 after; `grep -c "(experimental)" .claude/rules/quality-cli-help.md` prints 0 today and 1 or more after; `grep -c "removed::find\|tombstone" .claude/rules/subsystem-cli.md` rises (today only :30 matches "tombstones").
- Change: 1. subsystem-cli.md :30, :55, :148, :174, :224-226 and the Module Map rows as in the edit list. 2. quality-cli-help.md prefix bullet near :33 and the gate row at :90 as in the edit list.
- Test: `! grep -n "lenient" .claude/rules/subsystem-cli.md && grep -q "(experimental)" .claude/rules/quality-cli-help.md && uv run --directory .claude/tests pytest test_ai_config.py -k "CAgent or Catalog or SubsystemCli" -q` (the `-k` expression is not run here)
- Commit subject: `chore: the CLI rules state tombstones before plugin lookup, absolute PATH entries, strict env text and the help prefixes`

### Already done in phase 1
- Global flags paragraph and `--format` row (`subsystem-cli-commands.md:32,39`): seven global flags named, `--config`, `-l/--log-level`, `--global` root-only (8ca49e1e1). The reason sentence and the full root-only list are not there.
- `index sign --expires-in <DURATION>` (:210) and no `--expires-in-days` anywhere in `.claude/rules` (grep returns nothing).
- Login row names `--probe`/`--no-probe` and the hidden `--verify`/`--no-verify` removed at 1.0.0 (:196); the paragraph at :233 says "one is in flight" (the half that must still change is the "deleted whole" sentence).
- Exit 88 for `cascade check` and `repair`, and for `upgrade --check` (:65, :82-83); `self update --check` fails by cause (:153); `self setup` fails by cause (:141); `index list` ranking and exit 79 (973453474, 3b5b79b38); invalid public `OCX_*` value exits 78 (`subsystem-cli.md:36,127,205`).
- All code for this package: root flags, `build_api` JSON colour, 12 tombstones, absolute-`PATH` lookup, nearest-built-in hint, `login --probe` window, bare group exit 64.

### Outside the file set
- `test/tests/test_ci_export.py:131` docstring repeats "global-lenient contract": same wording as `subsystem-cli.md:148`; an acceptance module without a P2 owner, so SWEEP (P5) edits it. Docstring only.
- `.claude/rules/subsystem-interface-contract.md:73` ("exists only while a window is open") and `AGENTS.md:25` (the carve-out paragraph, "deprecated.rs ... deleted whole when it closes"), `adr_cli_plugin_pattern.md` rows (ADR lines 352-353): D7 (phase 4) owns them. D8 must not edit them; the two text sets disagree until D7 lands.
- Generated pages (`website/src/content/docs/reference/command-line/`, `cli.json` golden): untouched by this package.
- `subsystem-cli.md`, `-commands.md`, `-api.md`, `quality-cli-help.md` are in no other P2 brief (checked: `p2-briefs/*.md` name `subsystem-cli*.md` only in the ENV-CLEANUP brief, which defers to D8).

### Reversed decisions
- `subsystem-cli-commands.md:120`: "removed (0.7): plain usage errors" becomes tombstones (exit 64, `removed_spelling`).
- `subsystem-cli-commands.md:233`: "exists only while a window is open and is deleted whole when it closes" becomes "stays until 1.0.0; `removed.rs` is permanent".
- `subsystem-cli.md:30`: "tombstones stay valid" for `shell hook|init|env` becomes "no tombstone row; clap usage error, exit 64".
- `subsystem-cli.md:148`: "the global-lenient contract covers resolution failures only" becomes the strict statement.
- `subsystem-cli.md:224`: plugin lookup on `$PATH` becomes absolute entries only, behind the tombstone check.

### Risks
- Text for `config upgrade` unreadable-by-cause and for `would_*`/exit 88 states behaviour that SUCC (and the CLI step that removes `unreadable`) lands in the same phase; if D8 commits first the rule is briefly ahead of the code. Put D8 after SUCC in the integration order.
- The `removed` field name in `cli.json` comes from ADR C12 and is not in the schema yet (`crates/ocx_schema/src/cli.rs` has `retired` only); if CLI-JSON picks another name, the Deleted-table pointer is wrong. Use the prose pointer "the `removed` list of `cli.json`" only after CLI-JSON names it.
- STAB-HELP decides whether an internal leaf is hidden or labelled and the exact test names; the `(experimental)` bullet cites behaviour, not a test name, until that brief exists (none in `p2-briefs` at this time).
- The `-k` filters in both test commands were not run; the narrow gate may need adjusting to the real class names (`TestSubsystemCliCommandsTableCoverage` exists at `.claude/tests/test_ai_config.py:2111`).
- The ARGS-EVO-15 skill text asks for a failing gate on experimental use; the ADR forbids any runtime opt-in. The rule must follow the ADR and say so, or a worker may copy the skill.
