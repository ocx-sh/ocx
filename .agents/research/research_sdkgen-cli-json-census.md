# Research: cli.json structural census for SDK argument shapes

## Metadata

**Date:** 2026-12-21
**Domain:** cli
**Triggered by:** discussion `.agents/discussions/sdkgen-paired-flag-tristate.md` (sweep for argument shapes one field per flag cannot express)
**Expires:** 2027-03-21 (counts move with every CLI change; rerun before relying on them)

## Direct Answer

Source: `crates/ocx_schema/tests/golden/cli.json`. A scripted walk visited 88
commands and 496 visible arguments; 10 hidden or deprecated arguments were
excluded. Shapes that carry more than one independent typed field:

| Shape | Instances |
|---|---|
| Clean switch pair `X` / `no-X` (symmetric `overrides`) | 42 pairs, 12 names, plus login `probe` after hidden aliases drop |
| Symmetric `overrides` that is not two switches | 2: root `format` ⇄ `json`; `self setup` `profile` ⇄ `no_profile` |
| Flag with optional value (`min 0`, `require_equals`) | 7, all choice |
| `conflicts` | 123 argument entries |
| `requires` | 37 argument entries |
| `required_unless` | 7 argument entries |
| Valued flag with a CLI default | 9 |
| Choice flags | 39 arguments, 13 distinct choice sets |

## Findings

**Value types.** 201 switch, 112 string, 65 path, 42 identifier, 39 choice,
32 platform, 5 integer. Choice sets used more than once: `never`/`always` (7),
`bundle`/`simplesigning`/`both` (7), `github`/`gitlab` (6),
`keep`/`copy`/`skip` (6), the shell list (4), `api`/`git` (2).

**Clean pairs, with command counts.** `verify` 7, `purge` 6, `rekor_upload` 6,
`pull` 5, `consent` 4, `pinned` 3, `referrers` 3, `completion` 2, `hook` 2,
`keep_tag` 2, `bin_scan` 1, `dependencies` 1. Login `probe` / `no_probe` also
override two hidden deprecated ids and read as a clean pair once those drop.
No asymmetric relation and no pair off the `no-` naming exists.

**Optional-value flags (absent, bare, with value).** `env` and `package env`:
`shell`, `ci`; `package push`: `build_timestamp`, `ci_annotations`;
`self activate`: `shell`. All require `=`.

**Relations repeated across commands.**

| Relation | Arguments | Commands |
|---|---|---|
| conflicts | `key` against `fulcio_url`, `identity_token_*`, `no_tty` | 5 |
| conflicts | `isolate` / `clean` | 5 |
| conflicts | `candidate` / `current` / `link` | 3 |
| conflicts | `shell` / `ci` / `show_patches` | 2 |
| conflicts | `manifest_only` against three link modes | 2 |
| requires | nine signing flags require `sign` | 2 |
| requires | six signing flags require `signing_target` | 1 |
| requires | `certificate_identity` ⇄ `certificate_oidc_issuer` | 2 |

`required_unless`: `package announce` `tags`; `package prune` `prerelease` and
`tags`; `package test` `command`; `patch publish` `base`; `patch test`
`descriptor` and `rules`. Each sits in a command that also declares
`conflicts`.

**Defaults.** Valued flags with one: root `color` `auto`; `index sign`
`expires_in` `30d`; `vendor` and `package vendor` `link_mode` `keep`;
`package announce` and `package claim` `index_repo` `ocx-sh/index` and
`transport` `api`; `package create` `compression_level` `default` and
`threads` `0`. All 201 switches default to `["false"]`.

**Environment.** Only 11 arguments carry an `env` field, all on the root
command, none half of a pair. 33 other arguments name a variable only in help
text (`[env: X]`), among them the negative side of `verify` (7 commands),
`consent` (4), `hook`, `completion` and `no_modify_path`.

**Other attributes.** `allow_hyphen_values` 4, `last` 6, `stdin_secret` 6,
`value_terminator` 4, `trailing_var_arg` 0. 67 positional operands, 21
optional, 38 repeatable. Global flags: `color`, `format`, `frozen`, `json`,
`offline`, `quiet`, `remote`.

**Negative switches with no positive form.** `no-tty` (5 commands),
`no-cache` (4), `no-libc-lint`, `no-default-annotations`, `no-modify-path`.

**Baseline against golden.** `crates/ocx_schema/contract/baseline/cli.json`
has 81 commands and 445 arguments; the golden has 88 and 506. Pairing was
gained on `package push` `rekor_upload` and on `exec` `pinned` and `consent`.
97 arguments added, 36 removed (`run`, `package describe`, `package info`).

## Negative

- No repeatable switch (count flag) among 201 switches.
- No `long` name differs in type or choice set across commands (166 names);
  36 names carry more than one help text (`verify` has three).
- The 409 arguments that differ between baseline and golden in other fields
  were not detailed.
