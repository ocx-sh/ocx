# Research: generated SDK argument surface as read at the call site

## Metadata

**Date:** 2026-12-21
**Domain:** cli
**Triggered by:** discussion `.agents/discussions/sdkgen-paired-flag-tristate.md` (the owner's remark that the boolean pairs read oddly)
**Expires:** 2027-03-21 (the SDK repositories move; recount before relying on the numbers)

## Direct Answer

Surveyed: goldens under `crates/ocx_sdkgen/tests/golden/{java,python,rust}/`
and hand-written code in the sibling checkouts `ocx-sdk-java` (with its
`ocx-gradle-plugin`), `ocx-sdk-python` and `ocx-sdk-rust`. Read with file
tools only, no shell.

- 36 hand-written call sites set a boolean on an argument class (Java 16,
  Python 14, Rust 6). None passes `false`, and none sets both sides of a pair.
- A boolean `true` emits `--<name>`; `false` emits nothing, in all three
  runtimes (`Argv.java:63`, `wire.py:313`, `wire.rs:199`).
- Fixed-set arguments are plain strings in all three languages; a typo
  type-checks and is rejected only when the argv is built.

## Findings

**Boolean names (Python golden `commands.py`; Java and Rust use the same
names in their casing).** 76 distinct: 57 positive, 19 negative. Of the
negative ones, 13 have a positive twin in the same class (`no_pull`,
`no_purge`, `no_rekor_upload`, `no_pinned`, `no_consent`, `no_referrers`,
`no_verify`, `no_probe`, `no_keep_tag`, `no_bin_scan`, `no_dependencies`,
`no_completion`, `no_hook`) and 6 stand alone (`no_tty`, `no_cache`,
`no_libc_lint`, `no_default_annotations`, `no_modify_path`, `no_profile`).
`no_profile: bool` sits beside a list-typed `profile`
(`commands.py:2436-2439`).

**Hand-written sites that use the negative side of a pair.**

| Repository | Site | Call |
|---|---|---|
| `ocx-sdk-java` | `ocx-gradle-plugin/…/ExecRunner.java:341-349` | `.withPinned(true).withNoConsent(true)` |
| `ocx-sdk-java` | `ocx-gradle-plugin/…/OcxServiceState.java:336-339` | `new PullArgs().withNoConsent(true)` |
| `ocx-sdk-python` | `docs/guide/hermetic-ci.md:73`, `docs/guide/reproducible-ci.md:36`, `tests/docs/examples/hermetic-frozen.py:10`, `tests/docs/examples/ci-lock-check.py:17` | `LockArgs(no_pull=True)` |
| `ocx-sdk-python` | `tests/integration/test_accept.py:120-127` | `LoginArgs(…, no_probe=True, …)` |
| `ocx-sdk-rust` | `tests/api.rs:19-24` | `.with_no_verify(true)` (twice) |
| `ocx-sdk-rust` | `tests/integration/child.rs:164-169` | `.with_no_probe(true)` |

Positive sides of pairs in use: `withPinned(true)` in the Gradle plugin
(`ExecRunner.java`, `OcxServiceState.java:245-249`,
`EnvironmentValueSource.java:133`).

**Doc comments on a pair.** Generated comments are the CLI help strings and
never say what leaving both unset does or what `false` does. The only prose
that does: `ocx-sdk-python/docs/guide/concepts/security.md:119-128` ("`verify`
and `no_verify`, both off by default. With neither set, `ocx` keeps its own
default, which is on.") and `ocx-sdk-java/docs/reference/setup-inputs.md:62`
("With neither flag the key stays.").

**Construction.** Java: public constructor for required arguments, immutable
`withX` for the rest. Python: frozen dataclass, required positional then
keyword-only. Rust: `new(…)` plus `with_x`, private fields, `Default` only
when nothing is required; a struct literal is refused by a compile-fail
doctest (`ocx-sdk-rust/src/surface.rs:277-284`).

**Fixed-set arguments.** `withLazyMode(String)`, `with_lazy_mode(impl
Into<String>)`, `log_level: str | None`. Accepted values live only in the
`argv.flag(…)` call and are checked at call time (`Argv.java:78-79`,
`runtime.py:679`). Affected: `lazy_mode`, `log_level`, `color`, `forge`,
`transport`, `signature_format`, `build_timestamp`, `ci_annotations`,
`toolchain_activate`, shell names.

**Lists.** Zero values is "omit the setter" in all three; no call
distinguishes an explicit empty list.

**Names that overlap.** `platforms: bool` on `IndexListArgs`
(`commands.py:622`) against `platforms: Sequence[str]` on export and import
(`:556`, `:1472`) and `platform` as a string or a list elsewhere (`:189`,
`:1141`). `keep_tag` and `no_keep_tag` are declared far apart in
`PackagePushArgs` (`commands.py:1640`, `:1684`). `SelfSetupArgs` carries
`hook`, `no_hook`, `completion`, `no_completion`, `profile`, `no_profile`.
`json` and `format` are global options, not argument-class members.

## Negative

- No hand-written call passes `false` to a negative-named boolean.
- No generated check refuses both sides of a pair.
- No SDK document says what `verify=False` does.
- The SDK repositories' root `README.md` files were not read.
