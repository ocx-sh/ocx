---
title: Flag value grammar
summary: The ARGS-VAL rows for switches and negation, optional values, lists and KEY=VALUE maps, repeated scalars, enums, durations, instants, the end-of-options marker, hyphen-leading values and caller values passed to a child, with the surface lint, argv probes and source screens that decide them
---

# Flag value grammar

Owns what value a flag takes and how argv is consumed: switches and `--no-` pairs, optional values, lists, `KEY=VALUE` maps, repeated scalars, enums, durations and sizes, instants and filters, `--`, values that begin with `-`, and caller values passed into a child's argv. Rows ARGS-VAL-01 to 34. The principle behind every row: a flag occurrence consumes exactly one argv element, or none. Operands, verbs and subcommand layout are `command-shape.md`; renames and deprecation windows are `surface-evolution.md`; env and config spellings and `--format` are `flag-env-config.md`; flag names, short letters, value names and the usage exit class (FAM-VOC-10, 12) are `family-vocabulary.md`; the scripts and the exemptions file are `checks.md` (this skill's siblings). Prefix abbreviation is UX-CLI-11, a global flag's position is UX-CLI-12, a forwarding command's help is UX-CLI-02, and the machine-output flag is UX-AGENT-01 and 02. `type=bool` under argparse is PY-CLI-06, and argparse's usage exit 2 is PY-CLI-05.

Contents: [Dates and versions](#dates-and-versions) · [Variables and scope](#variables-and-scope) · [Static surface lint](#static-surface-lint) · [Argv probes](#argv-probes) · [Source screens and reading heuristics](#source-screens-and-reading-heuristics) · [Judgment tests](#judgment-tests) · [Wrong and right](#wrong-and-right) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

Measured 2026-12-11 unless a row says otherwise.

| Fact | Source and date | Re-check |
|---|---|---|
| clap: `SetTrue` takes no value and a `Set` or `SetTrue` flag conflicts with itself (since 4.0.0, 2022-09); the `SetTrue` plus `num_args(0..=1)` hybrid that ARGS-VAL-01 forbids compiles since 4.5.30 (2025-02-24); clap rejects `--opt --` and `--opt -5` | clap changelog, latest 4.6.10 of 2026-11-24; 5.0 unreleased | each clap minor, at most every 6 months |
| clap 4.5.57 or later is needed when `value_terminator` and `last` share a command | one measured CLI's source comment; no upstream issue found | the next clap upgrade |
| argparse: `allow_abbrev` 3.5, `extend` 3.8, `BooleanOptionalAction` 3.9. 3.12 drops a second `--` and rejects options between positional groups (fixed in 3.13); `-1e3` parses as a value from 3.14; a flag with `nargs=REMAINDER` keeps `--` in 3.15; positional REMAINDER is unchanged from 3.12 to 3.15 and keeps `--` | measured on 3.12.3, 3.13.18, 3.14.7, 3.15.2 | each CPython minor |
| `--opt --` sets the value to `--` in click 8.5.1, commander 15.1.0 (Node 22.12 or later), cobra 1.10.2 with pflag 1.0.9, and Node 26 `util.parseArgs` with `strict: false` | measured | each major of each parser |
| cobra 1.10.2: `ArgsLenAtDash()` returns -1 after `SetInterspersed(false)` once `--` follows the first operand. pflag 1.0.9 `StringToString` splits on `,` only when the value holds two or more `=` | measured | each cobra minor |
| swift-argument-parser 1.8.2: `captureForPassthrough` and `allUnrecognized` keep `--`, `remaining` consumes it; no measured strategy makes `--` mandatory | measured | each minor. Until one is measured, a Swift passthrough command records its choice in an exemption row |
| The spaced form `--flag -value` is accepted by 4 of 8 measured parsers; the attached form `--flag=-value` by 8 of 8 | clap, argparse, click, commander, cobra, swift-argument-parser, `parseArgs` strict and non-strict | when a parser in the set changes major |
| git `--end-of-options` exists from 2.24.0 (release notes); the release date and the full list of honouring subcommands are not verified | measured on git 2.43.0 with `rev-parse` and `log` | every 12 months |
| Exemplar behaviours cited in rationales: git, gh, jq, npm, pip, docker, helm, markdownlint-cli 0.50.1, ruff 0.17.5 | measured | every 12 months. A fixed exemplar does not retire a rule |

**Pinned defaults** (house decisions, each overridable once by an adopter through a `[[pin]]` row in `exemptions.toml` that names a decision file): negation spelled `--no-<positive>` (ARGS-VAL-03); off-switch orphans listed in `orphans_allow` (04); an enum instead of interacting switches (07); a value word instead of an optional value (11); lists repeat and identifier lists also split on `,` (13); a repeated scalar is a usage error (16); one enum separator per tool (17); `<DURATION>` is `^[0-9]+(ms|s|m|h|d)$` with no unit in the flag name (18); `--` is mandatory on passthrough commands (22); an instant is RFC 3339 or a duration read as "ago" (33); a repeated map key is last-wins unless help says `duplicate keys are an error` (15). ARGS-VAL-07 and 18 are house rows that no measured foreign tool follows yet; of the measured foreign tools only cargo follows ARGS-VAL-16.

## Variables and scope

`CHECKS=.claude/skills/cli-json-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/cli-json-reference/checks` when installed globally). The scripts need Python 3.11 and the standard library. For the probes, `BIN` is the binary, `TOOL` its `[[tool]] name` in `vocabulary.toml`, and `VERSION` the X.Y.Z of the binary you ran, `SUB` one command name (add a deeper path's words after it), `SW` a switch and `FLAG` a valued flag on it (long names without dashes), `MAP` a `KEY=VALUE` flag, `DUR` a duration flag, `STUB` a dummy operand, and `SCRIPT` a Python argparse file.

- **Rejected** means the usage exit (64, or 2 under argparse: FAM-VOC-10) with an empty stdout (in machine mode, stdout holds only the UX-AGENT-03 error document, JDOC-SHAPE-30). stderr only locates the flag the error names. A usage exit with another cause (no project file found) is not a rejection, so run probes from an empty scratch directory with `HOME` pointed at an empty directory, stdin from `/dev/null`, `NO_COLOR=1`, the tool's offline flag, and every required operand stubbed.
- **Echo path.** ARGS-VAL-15 and 22 read the parsed value back through `--dry-run`, `--format json`, or a forwarded `env` or `printf`. Without one, the probe proves only accepted or rejected and the report says `did not run: ARGS-VAL-15 (no echo path)`.
- **Scope.** Rows bind the tools listed in the registry's `[[tool]]` table. A foreign tool checked with the same scripts gets `info:` lines, never findings. An existing flag that breaks a row passes only through an `[[exemption]]` row; ARGS-VAL-14 takes none.
- **Not in this file:** ARGS-VAL-02, 08, 19, 20, 27, 30, 31, 32 and 34 did not pass the selection bar (no measured agent failure, a parse-only check, or a CONSIDER row; the argparse version facts of 27 are in the dates table); 09 and 25 are retired; 24 is UX-CLI-11. Each number above is retired from the shipped tables and not reused. `surface_lint.py` still prints ARGS-VAL-02 (`--x --no-x` must be last-wins) and 19 (a typed, bounded numeric parser with its default shown) as SHOULD findings, and 08 (one `(default)` marker per switch pair) and 20 (a singular list value name) as `info:` notes. Silence 02 or 19 tool-wide with one `[[pin]]` row.

## Static surface lint

Dump each tool once, then lint the family's dumps together. A row that needs a field the help walk cannot read (`arity`, `delimiter`, `hyphen_values_allowed`, `overrides`, a switch default) prints `did not run: ARGS-VAL-NN (field NAME lost)`. That line is never a pass: run the row's block.

```sh
# one dump per tool: help for a binary, argparse-ast for a script
python3 -I "$CHECKS"/surface_dump.py --extractor help --tool "$TOOL" --tool-version "$VERSION" --vocabulary vocabulary.toml --retirements retirements.toml -o a.json -- "$BIN"
python3 -I "$CHECKS"/surface_dump.py --extractor argparse-ast --tool "$TOOL" --retirements retirements.toml -o b.json "$SCRIPT"
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml --exemptions exemptions.toml a.json b.json
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-VAL-03 | Spell negation only as `--no-<positive>`, a switch that never takes a value, and use `--clear-X` only to empty a list or map flag `--X` that it conflicts with. | pip `--no-binary <format_control>` is a valued `--no-` flag that agents read as a switch. One measured CLI ships 3 negation styles (`--no-X`, `--clear-X`, `--remove`). | `surface_lint.py`: no ARGS-VAL-03 line (it flags a valued `--no-*`, a standalone `--disable-X` or `--without-X`, and `--skip-X`, `--enable-X` or `--no-skip-X` beside a positive `--X`). | SHOULD |
| ARGS-VAL-04 | Give every `--no-X` a `--X` on the same command unless it switches off always-on behaviour that no config or env var can turn off and is listed in `orphans_allow`. | uv issue #3000: a behaviour switched on by env had no CLI way back. Agents also add no-op `--no-X` "for symmetry". | `surface_lint.py`: no ARGS-VAL-04 line. | SHOULD |
| ARGS-VAL-05 | Give sibling commands that write the same field the same switch pair set. | One measured CLI's `config registry add` rejects `--no-insecure`, which its sibling `set` accepts. Callers copy flags between siblings. | `surface_lint.py`: no ARGS-VAL-05 line. | SHOULD |
| ARGS-VAL-06 | On set, update, edit and config commands, make a boolean a tri-state pair in which absent means unchanged (clap `Option<bool>` folded from the pair, argparse `BooleanOptionalAction` with `default=None`), with no default on either member. | A plain `bool` cannot say "leave it alone", so every update resets the field (PowerShell cmdlet guidelines, `Nullable<bool>`, page for 7.5). | `surface_lint.py` on an argparse-ast dump: no ARGS-VAL-06 line. A help dump prints `did not run`: read the field type in source. | SHOULD |
| ARGS-VAL-10 | Attach an optional value with `=` only (clap `num_args(0..=1)` with `require_equals(true)` and `default_missing_value`), and declare no optional value under argparse or commander, which cannot enforce it. | A spaced optional value swallows the next operand: one measured Rust CLI's `export plugin --project REF` read the reference as a path and failed. npm `ls --depth --json` took `--json` as the depth and printed a human tree at exit 0. | `surface_lint.py`: no ARGS-VAL-10 line; help renders `--x[=<V>]`, never `--x [<V>]`; see block ARGS-VAL-10. | MUST |
| ARGS-VAL-12 | Make each flag occurrence consume exactly one argv element, except a fixed arity N>1 whose help line names every element, and read a list that can reach thousands of items from `--<noun>-from PATH` (or `-`), one item per line. | markdownlint-cli 0.50.1 `--disable <rules...>` ate `m.md` and printed usage at exit 0. 7 greedy flags across 58 measured check scripts. | `surface_lint.py`: no ARGS-VAL-12 line (needs `arity`); see block ARGS-VAL-12. | MUST |
| ARGS-VAL-13 | Make every list flag repeatable, split it on `,` in the parser too when no legal value contains a comma (clap `value_delimiter = ','`, argparse `action="extend"` with a splitting `type`), and say `repeatable` and `comma-separated` in help. | Splits in the command body gave 2 measured CLIs and their scripts 3 list grammars, so an agent cannot know which one a flag takes. An agent that repeats is never wrong. | `surface_lint.py`: no ARGS-VAL-13 line; see block ARGS-VAL-13. | SHOULD |
| ARGS-VAL-14 | Never comma-split a flag whose domain can hold a comma (globs, regexes, paths, URLs, free text, commands, `KEY=VALUE`), and say `commas are literal` in its help. | A delimiter corrupts `src/{a,b}/**` with no error. pflag 1.0.9 splits `a=1,b=2` into two keys but keeps `a=x,y`; gcloud (`^DELIM^`) and Helm (`\,`) had to invent escapes. | `surface_lint.py`: no ARGS-VAL-14 line, and each `unverified:` note on a string flag gets Read: comma-in-domain test. Source: see block ARGS-VAL-14. No exemption exists. | MUST |
| ARGS-VAL-17 | Make enum values exact-match and lowercase with one separator per tool and no space, list them in help and in the parse error, never set `ignore_case`, and keep each CLI value equal to the JSON enum value it maps to up to `-` against `_`. A value with a space takes no exemption. | Case folding widens the accepted set, so an agent learns `--format JSON` and sends it to a strict tool. gh `--reason` accepts `not planned`, a value with a space. | `surface_lint.py`: no ARGS-VAL-17 line; see block ARGS-VAL-17. | SHOULD |
| ARGS-VAL-18 | Take a duration as `<DURATION>` matching `^[0-9]+(ms\|s\|m\|h\|d)$` and a size as `^[0-9]+(B\|KiB\|MiB\|GiB)$`, put no unit in the flag name, and parse the flag, its env var and its config string with one shared function. | One measured CLI has 3 duration grammars; 5 measured scripts take a float `--timeout` beside `--budget-ms` and `--kill-after-s`. An agent reads `--pause 30` as minutes. Azure CLI guidelines: no units in argument names. | `surface_lint.py`: no ARGS-VAL-18 line; see block ARGS-VAL-18. | SHOULD |
| ARGS-VAL-23 | Never let a valued flag consume a next argument that is a declared flag, and grant hyphen-leading values per argument only (`allow_negative_numbers`, or `allow_hyphen_values` on the one passthrough argument, or one documented literal-next-token flag per command through an exemption row). | git `log --author --oneline` eats `--oneline` as the pattern and exits 0 empty. Command-wide leniency (commander `.allowUnknownOption()`, click `ignore_unknown_options`) turns `--forma` into an operand. | `surface_lint.py`: no ARGS-VAL-23 line; see block ARGS-VAL-23. | SHOULD |

Each block runs in the probe environment above; the grep lines are locators, and the reviewer confirms each hit.

```sh
# ARGS-VAL-10: the operand must reach the operand slot. Source hits need require_equals (Rust) or are findings on an option (Python, JS)
"$BIN" "$SUB" --"$FLAG" "$STUB"; echo "exit $?"
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' \
  | xargs -0 -r grep -H -n -E -e 'num_args *(= *)?\(? *0 *\.\.=? *1' -e 'Option<Option<' -e "nargs *= *['\"]\?['\"]" -e '\.option\([^)]*\[[A-Za-z-]+\]' --
# ARGS-VAL-12: a hit on a long flag is the finding unless it is a fixed arity that names every element
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' \
  | xargs -0 -r grep -H -n -E -e 'num_args *(= *)?\(? *[1-9][0-9]* *\.\.' -e "nargs *= *['\"][+*]['\"]" -e '<[A-Za-z_-]+\.\.\.>' -e 'multiple: *true' --
# ARGS-VAL-13: a list split in the command body, or a scalar whose doc says comma-separated
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' \
  | xargs -0 -r grep -H -n -E -e "split\(['\"],['\"]\)" -e 'comma[- ]separated' --
# ARGS-VAL-14: apply the comma-in-domain test to every delimiter
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' \
  | xargs -0 -r grep -H -n -E -e 'value_delimiter' -e 'action *= *.extend' --
# ARGS-VAL-17: any hit is a finding; then an uppercased value must be rejected with the valid values listed
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' \
  | xargs -0 -r grep -H -n -E -e 'ignore_case *(=|\() *true' -e 'case_sensitive *= *False' --
"$BIN" "$SUB" --format=JSON; echo "exit $?"
# ARGS-VAL-18: the first must be rejected, the second accepted
"$BIN" "$SUB" --"$DUR"=30 "$STUB"; echo "exit $?"
"$BIN" "$SUB" --"$DUR"=1500ms "$STUB"; echo "exit $?"
# ARGS-VAL-23: must be rejected (the switch is not a value); source hits are command-wide leniency
"$BIN" "$SUB" --"$FLAG" --"$SW" "$STUB"; echo "exit $?"
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' \
  | xargs -0 -r grep -H -n -E -e 'allowUnknownOption\(' -e 'ignore_unknown_options' -e 'prefix_chars' --
```

## Argv probes

No script in `checks/` runs these: each is a block line, and a probe that cannot reach the parser offline is reported as `did not run`, never as a pass.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-VAL-01 | Declare every boolean as a value-less switch (clap `SetTrue`, argparse `store_true` or `BooleanOptionalAction`, commander `--x` with `--no-x`) so that `--x=true` and `--x=false` are rejected, and validate operands so that `--x false` never runs at exit 0 with `false` skipped, warned past, or accepted as an operand value. | pflag 1.0.9 reads `--force=false` as off and `--force false` as on plus an operand. markdownlint-cli 0.50.1 `--json true m.md` skips `true` silently; git `status --short true` exits 0 empty because `true` became a pathspec. | see block ARGS-VAL-01; `surface_lint.py` ARGS-VAL-01 covers the dump; `type=bool` is PY-CLI-06. | MUST |
| ARGS-VAL-15 | Take a map flag as one `KEY=VALUE` per occurrence split on the first `=`, reject an empty key, a key with a space, or a missing `=` (unless help says a bare `NAME` copies the caller's variable and adds nothing when it is unset) naming the flag, keep `KEY=` as the empty string and every value a raw string, and state the duplicate-key policy in help. | docker accepts `-e 'A B=1'` and creates a variable named `A B`. 9 of 9 surveyed map surfaces split on the first `=`, none on the last. gh `-F n=007` sends `7`, so inference changes values silently. | see block ARGS-VAL-15 (needs an echo path). | SHOULD |
| ARGS-VAL-16 | Reject a repeated scalar valued flag (`--limit 1 --limit 2`) with the usage code: keep clap `ArgAction::Set` without `args_override_self(true)`, and give argparse an action that errors when its `dest` is already set. | Last-wins hides a wrapper that prepends a default, and argparse keeps the last value silently. jq is first-wins for `--arg` and last-wins for `--indent` in one binary. A map's repeat merges by key instead (ARGS-VAL-15). | see block ARGS-VAL-16. | SHOULD |
| ARGS-VAL-21 | Make the first bare `--` end option parsing on every command that has an operand, and take every later token literally. | POSIX guideline 10 is the only portable route for an operand that begins with `-`. Hand-rolled parsers and commander `allowUnknownOption` lose it. | see block ARGS-VAL-21. | MUST |
| ARGS-VAL-22 | Make `--` mandatory on a passthrough command and show it in Usage (`... -- <ARGV>...`) with one example that forwards a `-`-leading child flag: clap `last = true` with `allow_hyphen_values = true`, never `trailing_var_arg`, and strip exactly one leading `--` where the parser keeps it (argparse REMAINDER, commander `passThroughOptions`, click, cobra). | npm `run x --foo` drops `--foo` at exit 0. One measured Rust CLI's `package exec` made `--` optional, so wrapper and child flags mis-route. cobra `ArgsLenAtDash` cannot prove the marker after `SetInterspersed(false)`. | see block ARGS-VAL-22. | MUST |
| ARGS-VAL-28 | Write a value that can begin with `-` in the attached form (`--flag=-5`) in help examples and generated commands, and accept that form on every valued flag. | The spaced form `--flag -5` is consumed by 4 of 8 measured parsers and rejected by the other 4; the attached form works in 8 of 8. | see block ARGS-VAL-28. | SHOULD |
| ARGS-VAL-29 | Treat `--` after a valued flag as the terminator so the flag reports a missing value, and add a value parser that rejects `--` under click, commander, cobra and `parseArgs` with `strict: false`. | click 8.5.1, commander 15.1.0 and cobra 1.10.2 return `opt="--"` for `--opt -- cmd`, so a wrapper's `--opt "$EMPTY" -- cmd` loses its terminator and the child's flag lands on the wrapper. | see block ARGS-VAL-29. A typed flag that rejects `--` as an invalid value conforms. | MUST |
| ARGS-VAL-33 | Parse every filter, instant and pattern value before the query runs: an instant flag (`--since`, `--until`, `--before`, `--after`, `--expires`) takes RFC 3339 or a `<DURATION>` read as "ago", an invalid value or an unknown member of a known selector set is rejected naming the flag, and a valid filter that matches nothing exits 0 with an empty result. | git `log --since=banana` exits 0 empty, which an agent reports as "no commits". markdownlint-cli 0.50.1 accepts `--enable NOSUCH`, so a typo enables nothing. | see block ARGS-VAL-33. | MUST |

```sh
# ARGS-VAL-01: the first two rejected; the third exits non-zero before any work, with stderr naming `false`. Exit 0, or an exit that shows work ran with `false` as an operand (a registry or network error such as 69), is the finding.
"$BIN" "$SUB" --"$SW"=true "$STUB"; echo "exit $?"
"$BIN" "$SUB" --"$SW"=false "$STUB"; echo "exit $?"
"$BIN" "$SUB" --"$SW" false; echo "exit $?"
# ARGS-VAL-15: the first two rejected naming the flag; the echo shows K as a=b, L as a,b with no second key, M as the empty string
"$BIN" "$SUB" --"$MAP" =x "$STUB"; echo "exit $?"
"$BIN" "$SUB" --"$MAP" 'A B=1' "$STUB"; echo "exit $?"
"$BIN" "$SUB" --"$MAP" K=a=b --"$MAP" L=a,b --"$MAP" M= "$STUB"
# ARGS-VAL-16: rejected (a flag documented as repeatable or a map flag is out of scope)
"$BIN" "$SUB" --"$FLAG"=1 --"$FLAG"=1 "$STUB"; echo "exit $?"
# ARGS-VAL-21: the result or the error treats -probe-value as an operand, never as an unknown option
"$BIN" "$SUB" -- -probe-value; echo "exit $?"
# ARGS-VAL-22: the first rejected with stderr mentioning --; the second prints exactly [-x]; Usage shows ' -- '
"$BIN" "$SUB" "$STUB" printf '[%s]' -x; echo "exit $?"
"$BIN" "$SUB" "$STUB" -- printf '[%s]' -x
"$BIN" "$SUB" --help | grep -n -F -e ' -- '
# ARGS-VAL-28: any rejection must not name -probe-value as an unknown option
"$BIN" "$SUB" --"$FLAG"=-probe-value "$STUB"; echo "exit $?"
# ARGS-VAL-29: rejected with a missing-value error
"$BIN" "$SUB" --"$FLAG" -- "$STUB"; echo "exit $?"
# ARGS-VAL-33: the first rejected naming the flag; the second exits 0 with an empty item list
"$BIN" "$SUB" --since=banana; echo "exit $?"
"$BIN" "$SUB" --since=2999-01-01T00:00:00Z --format json; echo "exit $?"
```

## Source screens and reading heuristics

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-VAL-07 | Replace related switches with one `--<noun> a\|b\|c` enum when their 2^n table holds an invalid combination or encodes 3 or more modes. | One measured release bot's `--no-arm` plus `--arm-only` encode 3 modes and leave a meaningless fourth, which callers then hit. | Read: third-state test, "Can a caller pass two of these and get an error from us?" Candidates: switch pairs joined by `conflicts_with` or `requires`. | SHOULD |
| ARGS-VAL-11 | Give a new flag either a value or no value, using a value word (`--compression=none\|gzip`) or two flags where a bare form tempts. | clig.dev: "allow a special word like 'none'". ruff 0.17.5 `--add-noqa=false` stored the word `false` in the source file as text. | Read: bare-form test, "Is `--x` followed by any operand always meant as x with its default?" | SHOULD |
| ARGS-VAL-26 | Before a caller-supplied value enters a child's argv, put `--` ahead of it (git `--end-of-options` before a revision, git 2.24.0 or later), reject a leading `-` with the usage code, or allowlist its shape, and spawn through an argv array, never `sh -c`, with git URL fetches under `-c protocol.ext.allow=never`. | CWE-88: CVE-2022-30129 passed `--upload-pack` to `git clone` through a URL. `^[\w-]+$` still admits `-x`. | see block ARGS-VAL-26, then Read: origin test on every hit. | MUST |

```sh
# ARGS-VAL-26: spawn sites; a shell=True or sh -c hit is a finding, every other hit goes to the origin test
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.go' ':(glob)**/*.ts' ':(glob)**/*.js' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -E -e 'Command::new\(' -e 'subprocess\.' -e 'exec\.Command\(' -e 'child_process' -e 'shell *= *True' -e '"(ba)?sh",[[:space:]]*"-c"' --
# ARGS-VAL-22 source: every allow_hyphen_values body needs last = true; trailing_var_arg and ArgsLenAtDash are findings
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.go' \
  | xargs -0 -r grep -H -n -E -e 'allow_hyphen_values' -e 'trailing_var_arg' -e 'ArgsLenAtDash' --
```

## Judgment tests

A finding from a test reports as `unverified: reading heuristic ARGS-VAL-NN`.

| Test | Question | How to answer | Passes | Fails |
|---|---|---|---|---|
| Third-state test (ARGS-VAL-07) | Can a caller pass two of these switches and get an error from us? | 1. List the related switches. 2. Write all 2^n combinations. 3. Any combination invalid, or 3 or more modes encoded: one enum. | `--color` and `--no-color`: two states, last wins, no invalid pair. | `--no-arm` and `--arm-only`: three modes, the fourth combination means nothing. Use `--phase full\|gate\|arm`. |
| Bare-form test (ARGS-VAL-11) | Is `--x` followed by any operand always meant as x with its default? | 1. Write `--x OPERAND` for a real operand. 2. Ask whether a reader could take the operand as the value. 3. Yes: require a value, or split into two flags. | `--compression=none\|gzip`, value required. | `--compression [<C>]` where `--compression REF` reads `REF` as the compression. |
| Comma-in-domain test (ARGS-VAL-14) | Can one realistic legal value of this flag contain a comma? | 1. Name the domain (glob, path, URL, text, command, pair). 2. Write one legal value with a comma. 3. One exists: repeat only, no delimiter. | `--target x86_64-linux,aarch64-darwin`: target triples hold no comma. | `--include 'src/{a,b}/**'`: the glob is split into two broken patterns. |
| Origin test (ARGS-VAL-26) | Does this argv element come from outside the process? | 1. Trace the value to its source. 2. Caller, file, network or env: it is foreign. 3. Foreign with no `--` ahead, no leading-`-` rejection and no shape allowlist: finding. | A branch name the tool built itself, passed as `--branch=NAME`. | A user's repository URL passed bare to `git clone`. |

## Wrong and right

clap 4 derive, an optional value and a passthrough argument:

```rust
#[arg(long)] compression: Option<Option<String>>,              // wrong: `--compression REF` eats REF
#[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "gzip")]
compression: Option<String>,                                   // right: only `--compression=zstd` attaches
#[arg(trailing_var_arg = true, allow_hyphen_values = true)] argv: Vec<String>, // wrong: `--` optional
#[arg(last = true, allow_hyphen_values = true)] argv: Vec<String>,             // right: Usage shows `-- <ARGV>...`
```

argparse, a list and a switch:

```python
p.add_argument("--files", nargs="+")  # wrong: eats the operand that follows
p.add_argument("--file", action="append")  # right: repeat, paths may hold commas
# right: identifiers also split
p.add_argument("--tag", action="extend", type=lambda s: s.split(","))
p.add_argument("--fast", action=argparse.BooleanOptionalAction)  # right: --fast and --no-fast
```

commander, where neither optional nor variadic values are safe:

```js
program.option("--host [addr]").option("--tag <name...>");   // wrong: `--host app.js` takes app.js
program.option("--host <addr>")                               // right: value required
  .option("--tag <name>", "repeatable", (v, acc) => acc.concat(v), []);
```

## What agents get wrong here

Ranked by how often each class showed up in the measured CLIs, scripts and held-out tools; the ranking is a judgment from probe and audit frequency.

1. **Habit transfer.** Omitting `--` before child flags because git and npm make it optional (ARGS-VAL-22); `--force=true` and `--x false` from Go and PowerShell (01); `--format JSON` copied from another tool (17); `--opt -5` and `--opt "$EMPTY" -- cmd`, which work on click and commander and lose the value or the terminator elsewhere (28, 29). Write `--flag=value` as the one calling habit.
2. **Unsafe parser default.** `Option<Option<T>>` or `nargs="?"` without `require_equals` (ARGS-VAL-10); argparse left at last-wins and `nargs="+"` (16, 12; abbreviation is UX-CLI-11); `allow_hyphen_values` without `last`, or `trailing_var_arg` from memory (22, 23). Fix it in the scaffold, then lint.
3. **Hand-rolled grammar.** Splitting commas in the command body or on a glob flag (ARGS-VAL-13, 14); units in names and one duration parser per command (18); a map value with `,`, `=` or a missing key read differently per tool (15). One shared parser per value kind.
4. **Symmetry invention.** `--disable-X`, a no-op `--no-X` "for symmetry", two booleans where an enum belongs, a plain `bool` on a set command, and copying `--no-insecure` from `set` to `add` (ARGS-VAL-03, 04, 07, 06, 05).
5. **Silent acceptance.** Reading an empty result from `--since=banana` or from a flag-eating `--author --oneline` as "nothing found" (ARGS-VAL-33, 23). Parse every value before the work runs, and probe with planted bad values.
6. **Boundary misbelief.** Treating "argv array, no shell" as safe, validating with `^[\w-]+$`, or assuming `--` means the same to every child (ARGS-VAL-26).
