# Discussion: sdkgen paired `--[no-]flag` switches as one tri-state

State: handed-off → plan · Updated: 2026-12-21
Ratified: 2026-12-21 → plan
Settled: 13 settled, 24 tentative, 4 open
Confidence: the owner typed yes to nine restated items on 2026-12-21 and added the issue requirement in the next message; research dated 2026-12-21, re-verified the same day by `.agents/research/research_sdkgen-double-check.md`; the Java and Rust generated code was read, not run.

## Intent

Owner, 2026-12-21: sdkgen generates one boolean per flag, but a paired
`--flag` / `--no-flag` encodes a tri-state (yes, no, not specified). The
generated SDK surface should not present the pair as two independent booleans.

Owner, 2026-12-21, widened: check all similar cases where the generated
argument surface misstates what the CLI means, then go into a plan. The
boolean pairs "read a little bit weird" at the call site today.

Owner, 2026-12-21: double check the sweep once more before the plan. Result:
`.agents/research/research_sdkgen-double-check.md`.

## Non-goals

- [settled · agent] `self setup` `--profile` / `--no-profile` keeps its
  shape, a list plus a boolean. It is one command, and an empty list that
  silently meant `--no-profile` would be a trap.
- [settled · agent] Generated types do not check `conflicts`, `requires` or
  `required_unless`. The CLI stays the one validator: a violation returns
  exit 64 with a `usage_error` error document, which the SDK already types.
- [settled · agent] Fields whose `id` differs from the flag keep their
  names (`dir`, `name`, `predicate_type`, `self_view`, `trusted_root`). A
  better name is a clap id rename, a separate change.
- [settled · agent] The six lone `--no-X` switches stay `no_x: bool`
  (`no-tty`, `no-cache`, `no-libc-lint`, `no-default-annotations`,
  `no-modify-path`, `no-profile`). No `--X` exists to send for `true`.
- [tentative · agent] `cli.json` does not change, so the contract ledger and
  the baseline are untouched.
- [tentative · agent] No ruling on the stability level of the generated
  shape.

## Requirements

- [tentative · recon] One cause. `ArgNode` in `crates/ocx_sdkgen/src/ir.rs`
  never reads `overrides`, `conflicts`, `requires`, `required_unless`,
  `default`, `require_equals` or `num_args.min`, and nothing reports the
  dropped fields.
- [tentative · recon] `cli.json` already publishes the pairing: each side's
  `overrides` names the other (`pull` ⇄ `no_pull`). The live golden
  `crates/ocx_schema/tests/golden/cli.json` holds 43 pairs under 13 names:
  `bin_scan`, `completion`, `consent`, `dependencies`, `hook`, `keep_tag`,
  `pinned`, `probe`, `pull`, `purge`, `referrers`, `rekor_upload`, `verify`.
  Both sides of every pair agree on `stability`, `global`, `required`,
  `repeatable` and `short`. `interactive` is hidden and never reaches the IR.
- [tentative · recon] Not every mutual-`overrides` set is a boolean pair:
  `json` ⇄ `format` (switch against choice) and `profile` ⇄ `no_profile`
  (the positive side takes paths). Login's `probe` and `no_probe` also list
  two hidden deprecated ids. A pair detector requires two visible switches,
  each listing the other in `overrides`, and the `no-` name; it tolerates
  extra ids in `overrides` and leaves other sets alone.
- [tentative · recon] That predicate is lint rule `ARGS-VAL-02`
  (`.claude/skills/cli-json-reference/checks/surface_lint.py:295`), run by
  `task contract:lint` in CI. A `--X` / `--no-X` switch couple without mutual
  `overrides` fails the lint, so the generator cannot silently miss a pair.
- [tentative · recon] Today all three generators emit two independent
  booleans per pair (Java `withPull(boolean)` + `withNoPull(boolean)`, Python
  `pull: bool = False` + `no_pull: bool = False`, Rust private fields with
  `with_pull(bool)` + `with_no_pull(bool)`). An explicit `false` emits
  nothing. Both true emits both flags in declaration order, and clap is
  last-wins: the negative wins for `pull`, the positive wins for `keep_tag`
  on `package push`, where the negative is declared first.
- [tentative · recon] Under one optional boolean an explicit `false` changes
  meaning in all three languages, from "emit nothing" to "emit `--no-X`".
  The removed negative setter fails loudly (compile error in Java and Rust,
  `TypeError` in Python). No hand-written call site passes `false` to a pair
  field.
- [tentative · recon] "Unset" differs by pair (fixed default, env or config
  ladder, own state as in `bin_scan`, context rule as in `rekor_upload`). The
  SDK cannot encode a default, only omit the flag.
- [tentative · recon] Generated doc comments are the CLI help strings. Seven
  of the 18 distinct pair help texts name the default on one side. None says
  what leaving both off does when a ladder decides, and none says what
  `false` does.
- [tentative · recon] Hand-written call sites on the negative side of a
  pair, 10: `ocx-sdk-java` Gradle plugin `withNoConsent(true)` (2);
  `ocx-sdk-python` `LockArgs(no_pull=True)` (4, docs and doc examples) and
  `no_probe=True` (1 test); `ocx-sdk-rust` `with_no_verify(true)` (2) and
  `with_no_probe(true)` (1). Paths:
  `.agents/research/research_sdkgen-double-check.md`.
- [tentative · recon] Choice flags are typed as plain strings: 38 arguments,
  16 ids, 12 value sets reach the SDK. The SDK already refuses a value
  outside the set when it builds the argument list, so a typed set removes no
  freedom. It moves the refusal to compile or type-check time. The CLI
  accepts value aliases (`--shell=sh`, `--ci=github-actions`) that `cli.json`
  does not list, and the SDK refuses those.
- [tentative · recon] Hand-written call sites that pass a choice value as a
  string, 14, all in the Gradle plugin (`withLogLevel("warn")`,
  `withColor("never")`, `withLazyMode("never")`). Three Java SDK tests pass
  an invalid string on purpose and cannot be written against an enum.
- [tentative · recon] The SDKs already generate enums for report fields. Four
  of the 12 argument value sets equal a report enum value for value. An
  argument enum named from its id has the same name as the report types
  `SignatureFormat`, `Forge` and `Transport`.
- [tentative · recon] Seven flags take an optional value (`num_args` 0 to 1,
  `require_equals`), and the SDK cannot send the bare form of any. The
  capability is missing where bare means autodetect: `env --shell`,
  `package env --shell`, `env --ci`, `package env --ci`,
  `package push --ci-annotations`. Bare `package push --build-timestamp`
  equals `=datetime`, and bare `self activate --shell` equals absent.
  `cli.json` does not say what bare means; the seven look the same in it.
- [tentative · recon] Checked and faithful: CLI defaults, `required`,
  positional order (no shift in any current command), hidden arguments.
- [tentative · recon] Once the generator pairs, adding `--no-X` beside an
  existing `--X` is an additive CLI change that turns the generated boolean
  into an optional one. `crates/ocx_sdkgen/src/compat.rs` does not read
  `overrides`.

## Decisions

- [settled · human] Outcome shape is a plan (owner, 2026-12-21), after a
  sweep for similar cases.
- [settled · human] No SDK and no version carrying this surface is released
  (owner, 2026-12-21): the generated shape may change freely, with no alias
  and no deprecation window.
- [settled · agent] A pair becomes one optional boolean: Java
  `withPull(boolean)` with never-called as unset, Python
  `pull: bool | None = None`, Rust field `pull: Option<bool>` with
  `with_pull(bool)`. `true` emits `--pull`, `false` emits `--no-pull`, unset
  emits nothing. The negative setter and field are removed.
- [settled · agent] sdkgen derives the pair from `cli.json` as it is, on
  the `ARGS-VAL-02` predicate. No `cli.json` field is added.
- [settled · agent] The doc comment of a pair field is generated from both
  help strings and states the three cases: `true`, `false`, and unset as
  "neither flag is passed; ocx decides".
- [settled · agent] A choice flag is typed as its closed value set: an enum
  in Java and Rust, `Literal[...]` in Python. One type per flag id, shared by
  every command that carries the flag.
- [settled · agent] All seven optional-value flags get a way to send the
  bare form: a no-argument setter in Java (`withCi()`), `True` in Python
  (`ci=True`), a second setter in Rust.
- [settled · agent] The three SDK repositories regenerate in the same
  change series and their call sites move to the new spelling.
- [settled · human] The plan creates one GitHub issue in each SDK
  repository (owner, 2026-12-21, typed after the yes): `ocx-sh/ocx-sdk-java`,
  `ocx-sh/ocx-sdk-python`, `ocx-sh/ocx-sdk-rust`. Each issue tracks that
  repository's regeneration and call-site moves. The owner named the SDK
  repositories only; an issue in `ocx-sh/ocx` was not asked for.

## Success criteria

- [tentative · agent] No generated field or setter exists for the negative
  side of any of the 43 pairs.
- [tentative · agent] For a pair, generated code builds `--pull` for `true`,
  `--no-pull` for `false` and nothing for unset, shown by a test in each
  language.
- [tentative · agent] A value outside a choice set does not compile in Java
  and Rust and fails the type check in Python.
- [tentative · agent] Bare `--ci` and bare `--ci-annotations` can be sent
  from each SDK.
- [tentative · agent] `crates/ocx_schema/tests/golden/cli.json` and
  `crates/ocx_schema/contract/baseline/cli.json` are unchanged.
- [tentative · agent] `ocx-sdk-java` (with `ocx-gradle-plugin`),
  `ocx-sdk-python` and `ocx-sdk-rust` build and pass their suites on the
  regenerated code.
- [tentative · agent] One open GitHub issue per SDK repository names the
  change, and the pull request of that repository closes it.

## Research

- `.agents/research/research_sdkgen-double-check.md` (2026-12-21): direct
  re-verification of the notes below. It corrects six of their statements;
  where it disagrees with them, it is right.
- `.agents/research/research_sdkgen-paired-flag-prior-art.md` (prior-art web
  scan, 2026-12-21): nullable boolean dominates in typed consumers; enum only
  in build tools; usage-spec, kong and cyclopts publish negation as an
  explicit field; clap maintainers hold that a `no-` prefix alone does not
  identify a negation.
- `.agents/research/research_sdkgen-paired-flag-codebase-recon.md` (codebase
  recon, 2026-12-21): pipeline, emitters, per-pair unset semantics, non-pair
  override sets, consumers.
- `.agents/research/research_sdkgen-cli-json-census.md` (2026-12-21): counts
  of every argument shape in the live `cli.json`.
- `.agents/research/research_sdkgen-call-site-reading.md` (2026-12-21): how
  the generated classes read in the three SDK repositories.
- `.agents/research/research_sdkgen-argument-mapping-audit.md` (2026-12-21):
  what the IR and emitters drop or flatten, with instances.

## Related

- `crates/ocx_sdkgen/src/ir.rs` (argument IR, `ArgNode`, `ValueKind`; no pair
  concept), `crates/ocx_sdkgen/src/shape.rs`
- `crates/ocx_sdkgen/src/java/args.rs`, `crates/ocx_sdkgen/src/python.rs`,
  `crates/ocx_sdkgen/src/rust.rs` (emitters)
- `crates/ocx_sdkgen/templates/java/sh/ocx/sdk/Argv.java`,
  `crates/ocx_sdkgen/templates/python/wire.py`,
  `crates/ocx_sdkgen/templates/rust/wire.rs` (runtimes that build the
  argument list)
- `crates/ocx_sdkgen/tests/golden/{java,python,rust}/` (committed goldens;
  guarded by the `*_sdk_written_to_disk_is_the_committed_golden` tests in
  `crates/ocx_sdkgen/src/lib.rs`)
- `crates/ocx_cli/src/options/pull.rs`, `crates/ocx_cli/src/options/keep_tag.rs`
  (clap pairs via `overrides_with`)
- `crates/ocx_cli/src/command/env.rs`,
  `crates/ocx_cli/src/command/toolchain_env.rs`,
  `crates/ocx_cli/src/command/package_push.rs` (optional-value flags)
- `.claude/rules/subsystem-interface-contract.md`,
  `.claude/artifacts/adr_ocx_interface_contract.md`
- Sibling checkouts: `ocx-sdk-java`, `ocx-sdk-python`, `ocx-sdk-rust`

## Open questions

- [NEEDS CLARIFICATION: is the generated argument-class shape (setter and
  field names) covered by the "ocx-sdkgen CLI with its output layout"
  interface, and at which stability level?]
  Recommended: no ruling for this change — nothing carrying the shape is
  released; `website/src/content/docs/stability.md` has no SDK entry.
- [NEEDS CLARIFICATION: how is an argument enum named where its id equals a
  report type name (`SignatureFormat`, `Forge`, `Transport`), and is a
  same-valued report enum reused?]
  Recommended: one argument enum per flag id in the arguments namespace, no
  reuse — `cli.json` does not link an argument's values to a schema type, and
  equal values are a coincidence (`--ci` shares values with report enum
  `Forge` and names a CI provider).
- [NEEDS CLARIFICATION: what is the Rust name of the bare-form setter, and
  is `True` the right Python spelling?]
  Recommended: decide in the plan — `cli.json` does not say what bare means,
  so the name must be generic and cannot say "autodetect".
- [NEEDS CLARIFICATION: should the compat gate report a `--no-X` added
  beside an existing `--X`?]
  Recommended: no — the setter signature is unchanged and a lone positive
  switch is off by default, so `false` keeps meaning off; note it in the
  plan's risks.

## Verification

- `cargo test -p ocx_sdkgen`: the golden guards in
  `crates/ocx_sdkgen/src/lib.rs` pass on regenerated goldens, and
  `crates/ocx_sdkgen/tests/{sdk_python,sdk_rust,conformance,spawn_conformance}.rs`
  pass.
- A generator test shows both outcomes of the pair rule on a fixture: a
  switch pair is merged; a lone `--no-X`, a valued `X` beside a switch
  `no-X`, and a switch that overrides a choice flag are not.
- One test per language builds the argument list for `true`, `false` and
  unset on a pair, for a typed choice value, and for the bare form.
- `git diff --stat` shows no change under `crates/ocx_schema/tests/golden/`
  or `crates/ocx_schema/contract/`; `task contract:lint` passes.
- `task verify:scoped --force` per task in this repository.
- Each sibling repository regenerates, builds and passes its own suite.
