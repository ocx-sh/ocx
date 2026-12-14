---
title: Operands, verbs and command shape
summary: ARGS-CMD rows for operand versus flag, the family verb registry, the command tree, mode flags, the --check gate contract, external subcommands, operand arity and stdin invariance, with the lint and binary probes that decide them
---

# Operands, verbs and command shape

Owns the call shape of a command: which input is a positional operand and which a flag, what a leaf and a group are named, when a mode flag must become its own command, how a gate exits, how external subcommands dispatch, how many operands a command accepts, and why stdin never picks the request. Rows ARGS-CMD-01 to 25. 21 is retired. 11 (at most 30 top-level commands), 13 (one visible convenience alias from `[aliases]`, every hidden alias a `retirements.toml` row) and 16 (twin leaves share every shared flag's spec) ship no row here: `surface_lint.py` still prints 11 as `info:` and 13 and 16 as SHOULD findings. Siblings in this skill own the neighbours: value syntax, `--` and `-` are `value-grammar.md` (ARGS-VAL); renames, tombstones and the retired-name table are `surface-evolution.md` (ARGS-EVO); flag names, the `--quiet` spelling, `--locked`/`--frozen` and the usage exit class are `family-vocabulary.md` (FAM-VOC); the surface dump, baselines and exemptions are `checks.md` (FAM-GATE). Shipped rows cited, never restated: UX-CLI-07 (one verb per meaning per level, groups are nouns), UX-CLI-09 and 10 (typo suggestions, install hints), UX-CLI-11 (no prefix abbreviation), UX-ACT-13 (`--dry-run`), UX-CLI-20 and 21 (colour follows the output stream), CLI-09, SW-CLI-31 and PY-CLI-05 (language CLI contracts). Every row binds family tools, the ones listed in `vocabulary.toml`; a foreign tool's hits print as `info:` notes. A tool that mirrors a third-party CLI argument for argument is exempt as a whole: leave it out of `[[tool]]`, so its hits print as `info:`, and name the mirrored CLI in the stability document.

Contents: [Dates and versions](#dates-and-versions) · [Running the checks](#running-the-checks) · [Operands and names](#operands-and-names) · [Verb meaning](#verb-meaning) · [Mode flags and gates](#mode-flags-and-gates) · [External subcommands](#external-subcommands) · [Input acceptance](#input-acceptance) · [The verb registry](#the-verb-registry) · [Judgment tests](#judgment-tests) · [Examples](#examples) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

| Fact | Source and date | Re-check |
|---|---|---|
| Drift and error share exit 1: `cargo fmt --check` and `rustfmt --check` (syntax error), `uv lock --check` (missing lockfile), `ruff check` (missing file) | measured: cargo 1.100.1, uv 0.13.9, ruff 0.17.5, 2026-12-11 | each minor of the tool, at most every 12 months |
| ruff `format --diff` exits 1 on a difference; `check --fix --exit-non-zero-on-fix` exits 1 with 0 findings left; black `--diff` never gates, `--check` exits 0/1/123 | ruff 0.17.5 measured; black docs fetched; 2026-12-11 | 12 months |
| terraform `plan -detailed-exitcode`: 0 clean, 1 error, 2 diff | HashiCorp docs, fetched 2026-12-11 (not run) | 12 months |
| A planted `./BIN-zed` runs under `PATH=.:$PATH` and `PATH=:$PATH` in git 2.43.0, cargo 1.100.1 and one measured Rust CLI; gh 2.105.0 and docker 29.10.0 never dispatch from PATH | measured 2026-12-11 | each major of the tool |
| Built-ins beat externals in every surveyed tool; kubectl never lets a plugin override a built-in; cargo aliases cannot redefine a built-in | kubectl plugin docs, cargo reference, fetched 2026-12-11 | 12 months |
| Surplus operand: clap 4 and argparse reject by default; cobra leaves accept arbitrary arguments unless `Args:` is set (v1.10.2); commander's default is unmeasured, so set `.allowExcessArguments(false)`; pip 26.3 `pip list extra` exits 0 | measured and docs, 2026-12-11; cobra args.go fetched 2026-11-27 | each parser major |
| clap 4.6.10 declares relations through `conflicts_with`, `requires` and `ArgGroup`; the conflict wording drifts between 4.x minors | docs.rs, 2026-12-11 | each clap minor: match flag spellings, never full messages |
| Stdin state picks the request: httpie 3.2.4 sends POST under `/dev/null` or a pipe; ripgrep 14.1.1 given a pattern and no path searches stdin under a pipe and the working directory under `/dev/null` | measured 2026-12-11 | 12 months |
| Non-JSON at exit 0 under a JSON mode: `rg --json --files .`, `ruff --output-format json --fix --diff`, `docker ps -q --format json`; uv 0.13.9 `pip install req.txt` resolves a package `req-txt`; markdownlint-cli 0.50.1 skips a missing operand as an empty glob | measured 2026-12-11 | 12 months |

**Pinned defaults** (an adopter overrides each once, in `vocabulary.toml`, and records why): the four operand-pair categories of ARGS-CMD-01; the verb registry, its `gloss` and `forbidden` lists and the noun-leaf list (`[verbs]`, `noun_leaves`); the `update`/`upgrade`/`sync` split of ARGS-CMD-08; group depth 3 and singular group names (`[limits].depth`, `plural_ok`); the pending-work exit code, declared in the tool's stability document: 1 in 0/1/2 tools, and in a sysexits tool a code its error table does not use (the catalog's UX-AGENT table and TS-CLI-01 give 65 to `data`, so a tool on those tables declares a different pending code); the usage code, 64, or 2 under argparse; the verdict verbs `check`, `validate`, `verify` or `test` (a single-verb check script whose name carries `lint` counts as `check`); `--check` as the only gate spelling.

## Running the checks

`CHECKS=.claude/skills/cli-json-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/cli-json-reference/checks` when installed globally). `BIN` is the binary name on PATH, `TOOL` its `[[tool]] name` in `vocabulary.toml`, and `VERSION` the X.Y.Z of the binary you ran. `SCRIPT` is a Python argparse file. Before a binary probe, `set -- "$BIN" group leaf` so that `"$@"` is the command path under test. `FIX` holds three fixture directories, `clean`, `drift` (known pending work) and `check_error` (a missing input or a syntax error). `PENDING` is the pending-work code the tool's stability document declares. `W` is an empty scratch directory. Run probes with `HOME` set to an empty directory and `NO_COLOR=1`.

```sh
# one dump per tool: help for a binary, argparse-ast for a script
python3 -I "$CHECKS"/surface_dump.py --extractor help --tool "$TOOL" --tool-version "$VERSION" --vocabulary vocabulary.toml --retirements retirements.toml -o a.json -- "$BIN"
python3 -I "$CHECKS"/surface_dump.py --extractor argparse-ast --tool "$TOOL" --retirements retirements.toml -o b.json "$SCRIPT"
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml a.json b.json
```

The lint exits 0 clean, 1 on findings, 2 on a usage error or a broken input; each finding line names its ARGS-CMD row. A help-walk dump loses `required`, `conflicts` and `hidden`: rows 04, 05 and 20 then print `did not run: ARGS-CMD-NN (field ... lost)`, which is never a pass. Lint several family dumps in one run so the cross-tool rows see them all.

## Operands and names

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-CMD-01 | Give a command at most one operand kind, the subject of its verb, and pass destination, context, role, mode and filter inputs as named flags unless the operands form a **pinned** pair category registered in `[[operand_pair]]` (a `set KEY VALUE` leaf is `category = "intrinsic_pair"`). | Two positionals that both parse get swapped silently: one measured CLI takes `release PATH REFERENCE`, both required, and an agent copies the order from a sibling. | `surface_lint.py --vocabulary vocabulary.toml surface.json`: more than one operand kind with no `[[operand_pair]]` row, or a `subject_placement` pair whose second operand is required. Read: named-role test for which input is the subject. | MUST |
| ARGS-CMD-02 | Pass each concept in one form across a tool, keyed by role: the subject is an operand, and the destination and the context are flags in every command. | One measured CLI takes `kind` as an operand in 3 commands and as `--kind` in 6, so the copied call `remove --kind skill x` is a usage error. | `surface_lint.py --vocabulary vocabulary.toml surface.json`: a concept key that is an operand on one command and a flag on another, or a `dest.*` or `ctx.*` concept passed as an operand. Declare synonyms in `[[concept]]`. | SHOULD |
| ARGS-CMD-03 | Give one concept the same operand name, position, requiredness and plurality on every sibling, plural exactly when repeatable, and name it by role, never by type. | One measured CLI names its subject `PACKAGES` in 14 commands, `IDENTIFIER` in 5, `PACKAGE` in 3 and `SOURCE` in 1: four lessons for one concept. | `surface_lint.py --vocabulary vocabulary.toml surface.json`: differing `value_name`, position, `required` or `repeatable` for one concept; a plural name that is not repeatable; an operand named `IDENTIFIER`, `STRING`, `VALUE`, `ARG`, `ARGS` or `INPUT`. | SHOULD |
| ARGS-CMD-04 | Make a flag required only for a valued role with no sensible default (destination, context, type, predicate), and never for the subject while an operand slot is free. | A subject as a required flag doubles the typing, defeats `xargs` and splits the call shape; measured check scripts carry 12 required flags, subject-shaped `--repo` and `--host` among them. | `surface_lint.py --vocabulary vocabulary.toml surface.json` (parser-model dump): a required subject-shaped long (`--package`, `--name`, `--path`, `--repo` and 6 more) on a command with no required operand and fewer than 2 repeatable operands. Read: named-role test, "could this be the single operand?" | SHOULD |
| ARGS-CMD-05 | Declare every flag relation (conflicts, requires, exactly one of) in the parser, and never check a flag-only combination in the handler. | A hand-coded `bail!("invalid combination")` names neither flag and is invisible to `--help`, completion and the dump; one measured Rust CLI carries 6 such sites beside about 145 declared relations. | `surface_lint.py --vocabulary vocabulary.toml surface.json` (parser-model dump): help says `mutually exclusive` while `conflicts` is empty. Source: see block ARGS-CMD-05. | SHOULD |
| ARGS-CMD-06 | Name every leaf with a registry verb, a `local_verbs` entry of its tool, or a listed noun leaf, and never with a forbidden synonym. | Agents invent `rm`, `ls`, `info` and `run` from other ecosystems, and `delete` where the registry means `remove`; foreign tools carry 22 to 76 leaves outside any registry, so an unregistered name has no prior to guess from. | `surface_lint.py --vocabulary vocabulary.toml surface.json`: a forbidden synonym is a finding naming the verb to use; a leaf outside all three lists is an `info:` note. | SHOULD |
| ARGS-CMD-09 | Open each leaf's help summary with its verb or a word from that verb's `gloss`. | Help is what the agent reads to choose between leaves: one measured CLI summarises `patch push` as "Publish..." beside a `patch publish` leaf. | `surface_lint.py --vocabulary vocabulary.toml surface.json`: the first summary word, lowercased with a trailing `s` or `es` removed, is neither the verb nor in its `gloss`. Noun leaves are skipped. | SHOULD |
| ARGS-CMD-10 | Name every group with a singular noun that is not a registry verb, and keep every leaf at most 3 command words below the binary (**pinned**). | A verb group breaks noun-then-verb guessing: measured `export plugin` and a depth-4 `package pipeline generate ci`. | `surface_lint.py --vocabulary vocabulary.toml surface.json`: a group named after a verb, a path deeper than `[limits].depth`, or a plural group name not in `plural_ok`. | SHOULD |
| ARGS-CMD-12 | Ship the registry inverse of every verb that has one, in the same group, with operands that are a prefix of its partner's operands. | The agent that finds `add` guesses `remove` with the same argument: one measured CLI pairs `add REFERENCE` with `remove KIND NAME`, and ships `use` with no inverse. | `surface_lint.py --vocabulary vocabulary.toml surface.json`: a missing inverse sibling, or inverse operand names that are not a prefix of the partner's. | SHOULD |

```sh
# ARGS-CMD-05: each hit needs a declared relation, a test context, or an allow-handcoded: REASON comment (env or config layer only)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.go' \
  | xargs -0 -r grep -H -n -E -e 'cannot be (used|combined) with' -e 'mutually exclusive' -e 'parser\.error\(' --
```

## Verb meaning

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-CMD-07 | Use one verb for one effect class across every group and every tool of the family, and put the noun in the path instead of minting a second verb (extends UX-CLI-07 from one level to the family). | `describe` in one measured CLI and `inspect` in its sibling, `patch push` beside `patch publish` for one effect: the agent carries the wrong verb across. | Read: effect-class test. Question: do these two leaves change the same kind of state? Candidates: leaves with similar summaries across all family dumps. | SHOULD |
| ARGS-CMD-08 | Use `update` to refresh within the declared constraints, `upgrade` to rewrite the constraints and `sync` to converge a whole declared set, and name the target and scope in each help summary (**pinned**). | clig.dev calls update and upgrade confusing; one measured CLI keeps four `update` leaves as one effect only because each summary names its target. | Read: constraint test. Question: after this command, did the file that declares constraints change? Yes is `upgrade` only. Summaries of `update`, `upgrade` and `sync` without a target word go to the reviewer. | SHOULD |

## Mode flags and gates

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-CMD-14 | Make a mode flag its own command when it changes the record type, the top-level key set, the exit-code contract, the side-effect class beyond withholding writes, or how operands are read, keep format selectors, `--check`, `--diff` and `--dry-run` as flags, let any other flag only add keys to the default output, and give each operand slot one grammar. | One measured CLI's `self update --check` emits a different key set and exits 0 on an available update; `rg --json --files .` prints non-JSON at exit 0; uv 0.13.9 reads `pip install req.txt` as a package name. | See block ARGS-CMD-14. Read: command-split test for the side-effect class and for every operand re-type candidate. | SHOULD |
| ARGS-CMD-15 | Give every `--check` flag and every `check` command one exit contract: 0 when nothing would change, the declared pending-work code when something would, and a code that is neither for every error, a missing input included. | `cargo fmt --check` exits 1 for drift and for a syntax error, so an agent loops reformatting a file formatting cannot fix; one measured CLI's `self update --check` exits 0 on an available update while its other gates exit 65. | See block ARGS-CMD-15: `clean` 0, `drift` `PENDING`, `check_error` neither. A tool that declares no pending code gets one finding on the missing declaration. | MUST |
| ARGS-CMD-18 | Exit 0 from a report command that ran to completion, gate by default only in a verdict command, and gate any other command through `--check` alone, never through a second spelling. | `--exit-code` (git), `-detailed-exitcode` (terraform) and `--exit-zero` (ruff) are three spellings an agent learns per tool, and a report with a non-zero default needs an error-masking suffix in every pipeline. | See block ARGS-CMD-18. Read: verdict test for a leaf outside the verdict list that exits non-zero on `drift`. | SHOULD |
| ARGS-CMD-19 | Make `--quiet` remove the stdout payload and nothing else, so every exit code and every error line equals the run without it. | GNU grep 3.11 `grep -q` exits 0 on a hit even when a second file is missing, and an agent copies that shape into a gate; `git diff --quiet` keeps exit 128 and the error text. | See block ARGS-CMD-19: empty stdout on all three fixtures, the same exit codes as without `--quiet`, stderr non-empty on `check_error`. | SHOULD |
| ARGS-CMD-20 | Give `--diff`, `--fix` and `--write` one meaning each: `--diff` prints a unified diff and alone never changes the exit code, while `--fix` and `--write` apply the change, exit 0 on a clean end state and are declared conflicting with `--check`. | ruff 0.17.5 `format --diff` exits 1 while black's does not, and `check --fix --exit-non-zero-on-fix` exits 1 with 0 findings left: a third meaning of exit 1 beside drift and error. | `surface_lint.py --vocabulary vocabulary.toml surface.json` (parser-model dump): `--fix` or `--write` beside `--check` with no declared conflict. Exits: see block ARGS-CMD-20. | SHOULD |

```sh
# ARGS-CMD-14 key set, once per flag FLAG that is not a format selector: the second key list only adds keys, and jq must parse both
"$@" --format json | jq -c 'keys'
"$@" "$FLAG" --format json | jq -c 'keys'
# ARGS-CMD-14 operand grammar, per slot whose help names two kinds: exit 0 with no stderr line naming the value is the finding
"$@" zz-no-such-path; echo "exit $?"
"$@" ./zz-no-such-path; echo "exit $?"
# ARGS-CMD-15: for a check command, drop --check
cd "$FIX"/clean && "$@" --check; echo "clean $?"
cd "$FIX"/drift && "$@" --check; echo "drift $?"
cd "$FIX"/check_error && "$@" --check; echo "check_error $?"
# ARGS-CMD-18: on drift a report exits 0 bare and PENDING with --check; a verdict command exits PENDING bare
cd "$FIX"/drift && "$@"; echo "bare $?"
# ARGS-CMD-18: any hit is a second gate spelling
grep -n -E -e '"--(exit-code|detailed-exitcode|exit-zero|fail-on|strict-exit)"' surface.json
# ARGS-CMD-19: repeat per fixture; out.txt stays empty
cd "$FIX"/drift && "$@" --check --quiet >"$W"/out.txt; echo "quiet $?"; wc -c <"$W"/out.txt
# ARGS-CMD-20, on drift: --diff exits as the bare run; --fix exits 0 and the following --check exits 0
cp -R "$FIX"/drift "$W"/drift-fix && cd "$W"/drift-fix && "$@" --diff; echo "diff $?"; "$@" --fix; echo "fix $?"; "$@" --check; echo "check $?"
```

## External subcommands

These rows bind a family tool that dispatches `BIN-NAME` executables. A tool with no catch-all satisfies them by construction.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-CMD-17 | Dispatch to an external only for a name that is not a built-in, an alias, a hidden deprecated name or a retired name, and resolve a reserved name to its built-in or its tombstone without consulting PATH. | In one measured CLI a PATH binary named after a command removed one minor earlier ran with exit 0 for a call an agent remembers (measured twice, 2026-12-11). | See block ARGS-CMD-17: `EXTERNAL` on stdout for any reserved name is the finding, and a retired name prints its tombstone. | MUST |
| ARGS-CMD-22 | List every discovered external with its resolved path in root `--help` or a `plugin list` command, warn on shadowed, duplicate and non-executable entries, forward `--help` to the external, and pass it the user's arguments without its own name. | An agent cannot call a plugin it cannot list; cargo passes the name in argv while git does not, so one plugin breaks across a family; `git foo --help` looks for a man page and fails. | See block ARGS-CMD-22: the listing names `zed` and its directory, `zed --help` prints `argv: --help`, `help zed` prints the same, and `zed a b` prints `argv: a b`. | SHOULD |
| ARGS-CMD-23 | Resolve an external only from absolute PATH entries, skip empty and relative entries, and print the resolved path in the listing and under `--verbose`. | git 2.43.0, cargo 1.100.1 and one measured Rust CLI each ran a planted `./BIN-zed` under `PATH=.:$PATH`: an agent that enters an untrusted checkout runs the checkout's binary under a plausible name. | See block ARGS-CMD-23: `PLANTED` in either run is the finding, and so is an install hint built from `zed` (UX-CLI-10). | MUST |

```sh
# ARGS-CMD-17, once per built-in, alias, hidden deprecated and retired NAME
mkdir -p "$W"/ext && printf '#!/bin/sh\necho EXTERNAL\n' >"$W"/ext/"$BIN"-"$NAME" && chmod +x "$W"/ext/"$BIN"-"$NAME"
PATH="$W/ext:$PATH" "$BIN" "$NAME" --help
PATH="$W/ext:$PATH" "$BIN" "$NAME"
# ARGS-CMD-22
printf '#!/bin/sh\necho "argv: $*"\n' >"$W"/ext/"$BIN"-zed && chmod +x "$W"/ext/"$BIN"-zed
PATH="$W/ext:$PATH" "$BIN" --help; PATH="$W/ext:$PATH" "$BIN" zed --help
PATH="$W/ext:$PATH" "$BIN" help zed; PATH="$W/ext:$PATH" "$BIN" zed a b
# ARGS-CMD-23, from inside W
cd "$W" && printf '#!/bin/sh\necho PLANTED\n' >"$BIN"-zed && chmod +x "$BIN"-zed
PATH=".:$PATH" "$BIN" zed; PATH=":$PATH" "$BIN" zed
```

## Input acceptance

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-CMD-24 | Declare every command's operand arity, so a surplus operand exits with the runtime's usage code and a message naming the token, with passthrough after `--` exempt. | pip 26.3 `pip list extra` lists everything with exit 0, so a wrong call reads as a success. | See block ARGS-CMD-24: a usage-class exit (64, or 2 under argparse), empty stdout (in machine mode, stdout holds only the UX-AGENT-03 error document, JDOC-SHAPE-30), `zz-surplus` on stderr. On a repeatable last operand, pass `zz-no-such-path` and require an error naming it. | MUST |
| ARGS-CMD-25 | Decide the verb, method, target set and accepted operands from argv, env and config only, read stdin as data only on `-` or in a documented filter with no input operand, and let stdin's terminal state gate a prompt and nothing else. | An agent always runs with a non-terminal stdin: httpie 3.2.4 sends POST instead of GET under `/dev/null`, and ripgrep 14.1.1 given a pattern and no path searches stdin under a pipe and the working directory under `/dev/null`. | See block ARGS-CMD-25: the three runs agree on verb, targets and exit code, and the pipe run never times out. Each source hit outside a prompt or colour decision goes to the reviewer. | MUST |

```sh
# ARGS-CMD-24, after any required operands
"$@" zz-surplus >"$W"/out.txt 2>"$W"/err.txt; echo "exit $?"; wc -c <"$W"/out.txt; grep -c -F -e zz-surplus "$W"/err.txt
# ARGS-CMD-25: same argv three ways, observed through --dry-run or a scratch tree; on macOS use: script -q /dev/null "$@"
"$@" --dry-run </dev/null; echo "devnull $?"
printf x | "$@" --dry-run; echo "pipe $?"
timeout 30 script -qec "$* --dry-run" /dev/null; echo "pty $?"
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.go' ':(glob)**/*.ts' ':(glob)**/*.js' \
  | xargs -0 -r grep -H -n -E -e 'isatty\(0\)' -e 'stdin\(\)\.is_terminal' -e 'stdin\.isatty' -e 'stdin\.isTTY' -e 'IsTerminal\(.*Stdin' --
```

## The verb registry

**Pinned**; the full table with `gloss` lists is `[verbs]` in `$CHECKS/vocabulary.toml`. These are the rows agents miss most.

| Verb | Effect | Never name the leaf |
|---|---|---|
| `add` / `remove` | declare / undeclare an entry in the project manifest | `append`, `insert`, `require` / `rm`, `erase`, `drop` |
| `install` / `uninstall` | materialize into the host / delete the files and the record | `deploy` / `purge`, `destroy` |
| `list` / `show` | enumerate a collection / read one record or its content | `ls`, `catalog` / `info`, `view`, `print` |
| `inspect` | report metadata or resolution without mutating | `describe`, `examine`, `probe` |
| `build` | produce a local artifact from local source, no network | `make`, `pack`, `generate` |
| `push` / `pull` | upload to a remote store / download into the local store without activating | `upload`, `put` / `fetch`, `download` |
| `publish` | push plus index or announce | `release`, `deploy` |
| `exec` | run an external command in the composed environment | `run`, `invoke`, `launch` |
| `lock` | resolve and write pins | `freeze`, `pin`, `resolve` |
| `check` / `validate` / `verify` / `test` | drift, never writes / static schema check / signature check / run a candidate; all four gate by default | `diff`, `audit` / `lint`, `parse` / `confirm` / `try`, `preview` |
| `select` / `deselect` | mark one entry current / clear it | `use`, `default`, `switch` |
| `clean` / `prune` | collect unreferenced data / delete by a staleness predicate | `gc`, `purge`, `tidy` / `trim`, `expire` |

Noun leaves (read-only reports): `status`, `version`, `about`, `context`, `schema`, `env`, `deps`, `receipt`, `which`, `completion`, `tui`, `mcp`. A single-verb tool, such as a check script whose name carries the verb, may name its subcommands after the object checked.

## Judgment tests

**Named-role test** (ARGS-CMD-01, 02, 04). Question: which input is the thing the verb acts on? 1. Say the command as a sentence: "verb X to Y, in Z, as K". 2. X is the subject and the only operand; "to", "in" and "as" inputs are flags. 3. When two inputs both read as X, the pair must fit a pinned category (`copy SRC DST`, `set KEY VALUE`, `rg PATTERN [PATH...]`, `clone REPO [DIR]`, `log [REV] -- PATH...`); register each such command in `[[operand_pair]]` (a `set KEY VALUE` leaf is `category = "intrinsic_pair"`), else one becomes a flag. Passes: `push ./dist --to registry.example/app:1.2`. Fails: `release ./dist registry.example/app:1.2`, and `remove --name foo` on a command with no operand.

**Effect-class test** (ARGS-CMD-06, 07). Question: do two leaves change the same kind of state? 1. State each effect as what changes: manifest, local store, host, remote, or nothing. 2. Same effect: same verb, the noun goes in the path. 3. Different effect: different registry verbs, and each summary names its target. Passes: `inspect` in every family tool for a read-only metadata report. Fails: `describe` in one tool and `inspect` in its sibling; `rule push` beside `rule publish` for one upload.

**Constraint test** (ARGS-CMD-08). Question: after this command, did the file that declares constraints change? 1. Yes: `upgrade`. 2. No, it refreshes a lock, cache or index within the constraints: `update`. 3. It converges every declared entry: `sync`. Passes: `update` rewrites the lock within the declared ranges, summary "Refresh the lock within declared ranges". Fails: an `update` that bumps the manifest range.

**Command-split test** (ARGS-CMD-14). Question: does this flag change what the command is? 1. Run with and without it and compare record type, top-level keys and exit-code set. 2. Compare the side-effect class beyond withholding writes, and whether operands are read differently. 3. Any difference on a flag that is not a format selector, `--check`, `--diff` or `--dry-run` makes it a command. Passes: `update --check`, a gate on the same record. Fails: `self update --check` with its own keys and exit 0 on an available update; it becomes `self check`.

**Verdict test** (ARGS-CMD-18). Question: does this command's purpose conclude with a verdict? 1. Its verb is `check`, `validate`, `verify` or `test` (a single-verb check script whose name carries `lint` counts as `check`), or its summary promises pass or fail. 2. A caller would read a non-zero exit as "stop". 3. Both yes: gate by default; otherwise exit 0 and gate only through `--check`. Passes: `status` exits 0 while showing drift. Fails: a `plan` that exits 2 on pending changes with no flag.

## Examples

```rust
// wrong (ARGS-CMD-01): two required operands of two kinds; swapped, they still parse
struct Release { path: PathBuf, reference: String }
// right: the subject is the operand, the destination a named flag
struct Release { path: PathBuf, #[arg(long)] to: String }
```

```rust
// wrong (ARGS-CMD-05, 20): invisible to help and completion, and the message names neither flag
if args.fix && args.check { bail!("invalid combination"); }
// right
#[arg(long, conflicts_with = "check")] fix: bool,
```

```js
// wrong (ARGS-CMD-24): a surplus operand is never rejected explicitly
program.command('list').action(list);
// right
program.allowExcessArguments(false).command('list').action(list);
```

```python
# wrong (ARGS-CMD-25): an agent's stdin is never a terminal, so it always takes this branch
if not sys.stdin.isatty():
    body = sys.stdin.read()
# right: stdin is data only when the caller says so
if args.input == "-":
    body = sys.stdin.read()
```

## What agents get wrong here

Ranked by how often they bite: calling errors first, because every session makes calls and only some design commands.

1. **Stale or foreign vocabulary.** The agent calls a verb from training memory or a sibling tool: `run`, `info`, `describe` where `inspect` exists, `ls` where no alias exists. ARGS-CMD-06, 07.
2. **Shape copying across siblings.** The agent assumes flag versus operand, order or name from the last command it saw. ARGS-CMD-01, 02, 03, 12.
3. **Literal obedience to output and environment.** It runs a printed install hint, a PATH external for a retired name, or a checkout's `./BIN-foo`. ARGS-CMD-17, 22, 23, plus UX-CLI-10.
4. **Exit-contract misread.** It assumes `--check` exit 0 means clean, reads exit 1 as drift when it was an error, or copies `grep -q` into a gate. ARGS-CMD-15, 18, 19, 14.
5. **Silent acceptance.** A surplus or re-typed operand yields a plausible success (`pip list extra`, jq `-f`). ARGS-CMD-24, 14.
6. **Synonym invention when designing.** It takes the verb from the prompt: `rm`, `ls`, `info` and `run` from other ecosystems; `delete` where the registry means `remove`; `get` for download; a fifth `update`; `push` beside `publish`. ARGS-CMD-06, 07, 08.
7. **Convenience over contract.** A second positional "because the first one is", the subject as a required flag, a hand-coded conflict, `--exit-code` beside `--check`, a `--fix` that exits 1, an `isatty` branch that picks the request. ARGS-CMD-01, 04, 05, 18, 20, 25.
8. **Lifecycle gaps.** The feature ships without its inverse, or under a verb-named group. ARGS-CMD-12, 10.
