# Research: direct re-verification of the sdkgen argument-shape sweep

## Metadata

**Date:** 2026-12-21
**Domain:** cli
**Triggered by:** discussion `.agents/discussions/sdkgen-paired-flag-tristate.md` (owner asked for a second check before a plan)
**Expires:** 2027-03-21 (counts move with every CLI change; rerun before relying on them)

## Direct Answer

Every claim of the earlier notes was derived again from the repository, not
from those notes. Four sources were used:

- a scripted walk of `crates/ocx_schema/tests/golden/cli.json`;
- a run of the generated Python classes in
  `crates/ocx_sdkgen/tests/golden/python/`;
- a run of the built binary `test/bin/ocx` (it reports 0.7.0);
- reads of the clap definitions and of `crates/ocx_sdkgen/src/ir.rs` and
  `crates/ocx_sdkgen/src/compat.rs`.

The cause and the pair finding hold. Six statements in the earlier notes are
wrong and are corrected below. Where this note and an earlier one disagree,
this one is right.

## Findings

### Confirmed

- **Cause.** `ArgNode` in `crates/ocx_sdkgen/src/ir.rs` reads `id`, `long`,
  `position`, `value`, `required`, `num_args.max`, `repeatable`, `global`,
  `hidden`, `deprecated`, `allow_hyphen_values`, `last`, `value_terminator`,
  `stdin_secret` and `help`. It reads none of `overrides`, `conflicts`,
  `requires`, `required_unless`, `default`, `require_equals` and
  `num_args.min`. The struct has no `deny_unknown_fields`, so those fields
  are dropped without an error.
- **Counts.** 88 commands, 506 arguments, 496 visible.
- **Pairs.** 43 switch pairs under 13 names: `bin_scan` 1, `completion` 2,
  `consent` 4, `dependencies` 1, `hook` 2, `keep_tag` 2, `pinned` 3, `probe`
  1, `pull` 5, `purge` 6, `referrers` 3, `rekor_upload` 6, `verify` 7. Both
  sides agree on `stability`, `global`, `required`, `repeatable` and `short`
  in all 43. No visible `X` / `no-X` switch couple lacks mutual `overrides`,
  and no pair is split by visibility.
- **Explicit `false` emits nothing.** `LockArgs(pull=False)` builds `()`. The
  three runtimes emit a switch only when it is true:
  `crates/ocx_sdkgen/templates/java/sh/ocx/sdk/Argv.java:62`,
  `crates/ocx_sdkgen/templates/python/wire.py:313`,
  `crates/ocx_sdkgen/templates/rust/wire.rs:199`.
- **Both sides true emits both flags.** `LockArgs(pull=True, no_pull=True)`
  builds `('--pull', '--no-pull')`.
- **Choice flags.** 39 arguments over 13 value sets. A value outside the set
  is refused when the argument list is finished, before the child starts:
  `EnvArgs(lazy_mode='nevr')` raises `Refused: argument `lazy-mode` refused:
  not one of the accepted values`. Java passes the same list
  (`crates/ocx_sdkgen/tests/golden/java/sh/ocx/sdk/DirenvExportArgs.java`),
  and so does Rust (`crates/ocx_sdkgen/tests/golden/rust/commands.rs:774`).
  The CLI refuses the same value with exit 64.
- **Optional-value flags.** Seven, all choice-typed, all `require_equals`.
  The generated classes cannot send the bare form: `EnvArgs(shell='')` is
  refused and `EnvArgs(shell=True)` raises `TypeError` (run 2026-12-21).
- **Relations.** `conflicts` on 123 arguments, `requires` on 37,
  `required_unless` on 7. The CLI answers a violation with exit 64 and an
  error document (`kind: usage_error`, `detail: invalid_command_line`). Run:
  `ocx --format json exec --isolate --clean -- true`.
- **Positionals and required.** No switch is required. Declaration order
  equals `position` order in all eight commands with several positionals.
- **`self setup`.** `SelfSetupArgs(profile=['~/.zshrc'], no_profile=True)`
  builds `('--profile=~/.zshrc', '--no-profile')`.

### Corrected

- **Field names that differ from the flag: nine ids, not four.** Four are
  plural forms of repeatable flags: `companion_archives`, `facts`, `groups`,
  `platforms`. Five differ in substance: `dir` for `--records-dir` (2
  commands), `name` for `--records-name` (2), `predicate_type` for `--type`
  (3), `self_view` for `--self` (6), `trusted_root` for
  `--sigstore-trusted-root` (2). `self` and `type` are keywords in the target
  languages, so those two ids are deliberate.
- **Bare form: the gap is five flag sites, not seven.** `env --shell`,
  `package env --shell`, `env --ci`, `package env --ci` and
  `package push --ci-annotations` are `Option<Option<T>>` in clap, and bare
  means autodetect. `package push --build-timestamp` has
  `default_missing_value = "datetime"`, so bare equals
  `--build-timestamp=datetime`, which the SDK already sends.
  `self activate --shell` autodetects when bare and when absent, so the bare
  form adds nothing there. `cli.json` does not publish
  `default_missing_value`: the seven flags look the same in it.
- **"The negative wins when both are set" depends on declaration order.**
  `package push` declares `no_keep_tag` before `keep_tag` (argument index 2
  against 21). The generated classes emit `--no-keep-tag --keep-tag` there,
  so the positive wins. The binary is last-wins:
  `self activate --shell=bash --no-hook --completion --no-completion` prints
  1015 bytes, like `--no-completion` alone; the reverse order prints 98419
  bytes, like `--completion` alone.
- **Rust does not break at compile time on an explicit `false`.** Rust
  fields are private and are set through `with_pull(bool)`
  (`crates/ocx_sdkgen/tests/golden/rust/commands.rs:224`). Under a merged
  field `with_pull(false)` compiles before and after in all three languages,
  and changes from "emit nothing" to "emit `--no-pull`". What fails loudly
  is the removed negative setter: a compile error in Java and Rust, a
  `TypeError` in Python. No hand-written call site passes `false` to a pair
  field.
- **Help strings.** 18 distinct combinations of pair and help text exist.
  Seven name the default on one side ("(default)", "The default"). None says
  what leaving both off does when an environment variable or a config key
  decides, and none says what `false` does.
- **Lone negative switches: six, not five**, when `profile` / `no_profile`
  keeps its shape: `no-tty` (5 commands), `no-cache` (4), `no-libc-lint`,
  `no-default-annotations`, `no-modify-path`, `no-profile`.

### New

- **The pair predicate is already a lint.** Rule `ARGS-VAL-02` in
  `.claude/skills/cli-json-reference/checks/surface_lint.py:295` requires a
  `--no-X` switch and its `--X` switch to name each other in `overrides`.
  `scripts/contract_lane.py` runs that script under `task contract:lint`,
  which `taskfiles/ci.taskfile.yml:68` calls. No file under
  `crates/ocx_schema/contract/` names the rule. A generator that pairs on the
  same predicate cannot miss a couple the lint accepts.
- **The compat gate does not watch `overrides`.**
  `crates/ocx_sdkgen/src/compat.rs` matches arguments by `id`, then by
  spelling. It gates an added `requires` or `conflicts` (code G10) and does
  not read `overrides`. Consequence once the generator pairs: adding `--no-X`
  beside an existing `--X` is an additive CLI change, and it turns the
  generated boolean into an optional one, so an explicit `false` starts
  emitting `--no-X`.
- **Choice values that reach the SDK.** 16 ids over 12 value sets (root
  `format` is owned by the runtime). `ci`, `forge` and `ci_annotations` share
  `github` / `gitlab`. `link_mode`, `symlink_mode` and `hardlink_mode` share
  `keep` / `copy` / `skip`.
- **Enums already exist for report fields.** 76 `Enum` classes in
  `crates/ocx_sdkgen/tests/golden/python/types.py`, 90 `pub enum` in
  `crates/ocx_sdkgen/tests/golden/rust/types.rs`, and classes under
  `crates/ocx_sdkgen/tests/golden/java/sh/ocx/sdk/types/`. Four of the 12
  argument value sets equal an existing report enum value for value: `Forge`
  (`github`, `gitlab`), `SignatureFormat`, `Transport`, and `ActivateMode`
  for `toolchain_activate`. An argument enum named from its id has the same
  name as the report types `SignatureFormat`, `Forge` and `Transport`.
- **Value aliases.** The CLI accepts `--shell=sh`, `pwsh`, `nu`, `cmd` and
  `--ci=github-actions`, `gitlab-ci` (`crates/ocx_shell/src/shell.rs:1001`
  to `:1015`, `crates/ocx_shell/src/ci.rs:108`; the binary exits 0 for
  `sh`, `pwsh` and `nu`). `cli.json` lists canonical values only, so the
  generated classes refuse the aliases.
- **Hand-written call sites in the SDK repositories**, generated code
  excluded, paths relative to each repository root:
  - negative side of a pair, 10 sites. `ocx-sdk-java`:
    `withNoConsent(true)` at
    `ocx-gradle-plugin/src/main/java/sh/ocx/gradle/internal/ExecRunner.java:348`
    and `OcxServiceState.java:338` in the same directory. `ocx-sdk-python`:
    `LockArgs(no_pull=True)` at `docs/guide/hermetic-ci.md:73`,
    `docs/guide/reproducible-ci.md:36`,
    `tests/docs/examples/ci-lock-check.py:17` and
    `tests/docs/examples/hermetic-frozen.py:10`; `no_probe=True` at
    `tests/integration/test_accept.py:125`. `ocx-sdk-rust`:
    `with_no_verify(true)` at `tests/api.rs:21` and `:23`;
    `with_no_probe(true)` at `tests/integration/child.rs:168`.
  - positive side of a pair, 3 sites, unchanged by a merged field:
    `withPinned(true)` in the Gradle plugin.
  - choice value passed as a string, 14 sites, all in the Gradle plugin:
    `withLogLevel("warn")` 4, `withColor("never")` 4,
    `withLazyMode("never")` 6. Three Java SDK tests pass an invalid string
    on purpose: `ocx-sdk/src/test/java/sh/ocx/sdk/ArgvTest.java:410`, and
    `ocx-sdk/src/test/java/sh/ocx/sdk/integration/ValueCoverageTest.java:150`
    and `:161`.
  - `ocx-sdk-python` and `ocx-sdk-rust` hold no hand-written call site that
    passes a choice value.
- **Output of the commands that carry optional-value flags.** `env` and
  `package env` return `Raw` in the SDK (`cli.json` output modes `report`
  and `shell_stream`). `package push` returns `Outcome[PushReport]`.
- **A first probe misread a refusal as an empty argument list.** The Python
  `Argv` records a refusal and raises it in `finish()`. A reader that skips
  `finish()` sees `()` for a refused value. Every result in this note went
  through `finish()`.

## Negative

- The Java and Rust generated classes were read, not run. Only the Python
  classes were executed.
- `test/bin/ocx` was built on 2026-12-09. Its behaviour was not compared
  with the current head.
- The SDK repositories were searched as local checkouts, not on their
  remotes.
- `ocx-mirror-sdk` exists locally, names `sdkgen` nowhere and holds no
  generated tree. It was not searched for call sites.
- No open issue or pull request on the subject was found by a search for
  `sdkgen`. The GitHub connector was down, so the search ran through `gh`.
