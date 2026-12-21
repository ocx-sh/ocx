# Research: sdkgen argument mapping, lossy and flattened shapes

## Metadata

**Date:** 2026-12-21
**Domain:** cli
**Triggered by:** discussion `.agents/discussions/sdkgen-paired-flag-tristate.md` (sweep for cases like the paired switch)
**Expires:** 2027-03-21 (repo facts; re-read the cited lines before relying on them)

## Direct Answer

One cause covers every case. `ArgNode` (`crates/ocx_sdkgen/src/ir.rs:710-756`)
reads `id`, `long`, `position`, `value`, `required`, `num_args.max`,
`repeatable`, `global`, `hidden`, `deprecated`, `allow_hyphen_values`, `last`,
`value_terminator`, `stdin_secret`, `help`. It never reads `num_args.min`,
`require_equals`, `default`, `requires`, `conflicts`, `overrides`,
`required_unless` or `env`. Read with file tools only; nothing was run.

| Shape | CLI meaning | What a caller can write | Mismatch | Instances |
|---|---|---|---|---|
| Switch pair `X` / `no-X` | yes, no, unset | two booleans; `false` emits nothing | `false` does not negate; both-true emits both | 13 names |
| Optional-value flag | absent, bare, `=value` | absent or `=value` | bare form unreachable | 7 |
| Choice | closed set | any string | rejected when argv is built, not by the type | 39 arguments, 13 sets |
| `profile` / `no_profile` | paths, none, unset | a list and a boolean | both can be set; CLI resolves | 1 |
| `conflicts`, `requires`, `required_unless` | combination refused | any combination | error only from the CLI process | 123 / 37 / 7 entries |
| Field named from `id`, not `long` | flag is `--records-dir` | field `dir` | name differs from the flag | `dir`, `name`, `self_view`, `groups` |

## Findings

**Kinds** (`ir.rs:167`, `crates/ocx_sdkgen/src/shape.rs:82`,
`java/args.rs:58-90`, `python.rs:1528-1569`, `rust.rs:1540-1575`).

| IR kind | Java / Python / Rust, unset value | Push |
|---|---|---|
| Switch | `boolean false` / `bool False` / `bool false` | `switchFlag` / `switch` / `switch` |
| Switch with `stdin_secret` | `Secret null` / `Secret \| None` / `Option<Secret>` | `secret` |
| Single-value flag | `T` nullable / `T \| None = None` / `Option<T>` | `flag`, one `--long=value` token |
| Repeatable flag | `List.of()` / `()` / `Vec` | `flag`, one token per value |
| Positional | same typing | `positional` |
| Operand (`last`) | same | `operand`, after `--` |
| Choice | `String` / `str` / `String` | `flag(…, choices)` |

**Choice.** Never an enum. A bad value throws when argv is built
(`Argv.java:77-79`, `wire.py:333`, `wire.rs:218`). Hidden choice values are
filtered (`ir.rs:831`); the golden has none today. Per-choice help is dropped.

**Optional-value flags.** `shell` on `env`, `package env`, `self activate`;
`ci` on `env`, `package env`; `build_timestamp` and `ci_annotations` on
`package push`. Help text (read by the orchestrator from
`crates/ocx_schema/tests/golden/cli.json`): a bare `--shell` autodetects from
`$SHELL` or the parent process; a bare `--ci` autodetects the provider; both
exit 64 when detection fails. The SDK field is `shell: str | None`, so the
autodetecting form cannot be requested.

**Lists and defaults.** Unset and empty are the same value, and the CLI has no
"given as empty" either. An unset flag emits nothing, so the CLI default
applies; no generated default differs. Defaults appear in generated doc
comments only where the help text writes them by hand.

**Relations.** Only `required` is enforced, as `Presence.REQUIRED` at argv
build and through constructors. `required_unless`, `conflicts`, `requires`
and `overrides` are not; the CLI reports the miss.

**Globals.** `GlobalOptions` omits `format`, `json` and `quiet`
(`shape.rs:24`). The runtime always pushes `--format=json` (`Ocx.java:392`,
`runtime.py:646`, `runtime.rs:458`), so a caller cannot set either side of
that override pair.

**Hidden and deprecated.** 10 arguments dropped (`auth_type`, login's
deprecated `verify` pair, `interactive` pair twice, `reconcile`, `shell_pid`,
`handoff`). None is one the runtime needs.

**Naming.** Setter and field names come from the argument `id`: Java
`with` + Pascal, keyword fields get a `_` suffix; Python appends `_`
(`global_`); Rust `with_<id>`.

**Positionals.** A `last` operand goes after `--`; `value_terminator` inserts
a terminator. Optional positionals are concatenated in declaration order.
Orchestrator check on the golden: every command with two or more positionals
where an earlier one is optional (`package test`, `exec`) separates them with
a terminator and a `last` operand, so no shift occurs today.

## Negative

Faithful mappings, checked: CLI defaults, `required`, hidden arguments,
switch defaults (none is `true`), choice value lists, NUL and non-encodable
tokens. No flag has `num_args.max > 1`. No `TODO`, `FIXME` or `shortcut:`
marker in sdkgen names an argument shape.

## Leads

- Help text carries `[env: …]` and `[config: …]`, so the parent process's
  `OCX_*` variables change what an unset field does.
- A positional without `allow_hyphen_values` refuses a leading `-`
  (`Argv.java:108-113`).
