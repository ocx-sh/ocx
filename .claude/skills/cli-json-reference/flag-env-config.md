---
title: Flag, env and config seam
summary: The SEAM rows that tie a flag to its environment variable, config key and JSON spelling, fix the layer order, parse env values in one resolver, pick machine output with one selector, and read documents from a path or stdin, with the surface and schema lints, env probes and source screens that decide them
---

# Flag, env and config seam

Owns how one setting is spelled and resolved across a flag, its environment variable, its config-file key and the JSON a command reads or writes: name derivation, env value grammar, layer order and conflicts, the parser declarations that make a single resolver possible, the machine-output selector, `-o` as a destination, JSON on a pty, and flags that read a document. Rows SEAM-01 to 28. SEAM-19 is a pointer to FAM-VOC-07 and FAM-VOC-22; SEAM-29 and SEAM-30 were never minted, are retired and not reused. Switch and `--no-` grammar, lists on argv and durations are `value-grammar.md`; renaming or retiring an env var is `surface-evolution.md`; path classes in JSON (JDOC-NAME-25) and key case are `naming-and-encoding.md`; `--config`, `--project`, `-C/--directory` and the usage exit class (FAM-VOC-07, 10, 22) are `family-vocabulary.md`; the scripts, `exemptions.toml` and the `did not run` contract are `checks.md` (this skill's siblings). Cited, never restated: UX-AGENT-01 (the machine flag before and after the subcommand), UX-AGENT-02 (`--json` alias), UX-AGENT-14 (no secrets in model-facing output), UX-CLI-11 (no prefix abbreviation), UX-CLI-20 and CLI-07 (colour per stream), CLI-13 and GO-CLI-14 (the tool env prefix), CLI-15, GO-CLI-15 and SW-CLI-17 (the base layer order), CLI-10 (`--format` is one global), PY-CLI-05 (argparse keeps exit 2).

Contents: [Dates and versions](#dates-and-versions) · [Variables and scope](#variables-and-scope) · [Surface lint](#surface-lint) · [Config schema lint](#config-schema-lint) · [Env and layer probes](#env-and-layer-probes) · [Output and document probes](#output-and-document-probes) · [Source screens](#source-screens) · [Judgment tests](#judgment-tests) · [Wrong and right](#wrong-and-right) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

Measured 2026-12-11 with minimal programs unless a row says otherwise.

| Fact | Source and date | Re-check |
|---|---|---|
| No surveyed parser implements SEAM-05, 06, 07, 08, 09 or 13 through its own env binding: clap 4.6.10, argparse 3.14.10, click 8.5.1, commander 15.1.0, cobra 1.10.2 with pflag 1.0.10 and viper 1.21.0. Empty env is unset only in click and viper; only commander names the variable in a bad-value error; parser errors exit 2 (clap, argparse, click) or 1 (commander), never 78 | measured 2026-12-11 | each parser minor, at most every 6 months |
| clap 4.6.10 `conflicts_with` and commander 15.1.0 `.conflicts()` fire on an env twin set to `0`, `false`, empty or `1`; argparse and cobra with viper let an env value bypass the exclusion entirely. The uv issue #3000 class: fixed in uv by PR #3001 (2024-04-12) by removing the clap-level conflict, not by a clap change | measured 2026-12-11; uv issue and PR | each parser minor |
| Boolean env literals: clap `bool` takes `true`/`false` only, `BoolishValueParser` adds `y`, `FalseyValueParser` reads `banana` as true; click 8.5.1 takes 12 trimmed literals and raises on an unknown value (its docs still say "deactivating"); commander reads any value as true; viper `GetBool` reads `yes` and `on` as false | measured 2026-12-11 | each parser minor |
| clap and click lose a global `--json` that follows the first bad token, even with an `ignore_errors(true)` reparse (6 shapes); commander and an argparse `parse_known_args` prepass recover it, except after an invalid `--format` value. clap `overrides_with` between an env-bound flag and its negation fails with `cannot be used with` | measured 2026-12-11 | each clap and click minor |
| cargo derives `CARGO_TERM_COLOR` from the key `term.color`, ranks `--config` above env, and fails with exit 101 on `CARGO_TERM_COLOR=` | cargo configuration reference and probe, 2026-12-11 | every 12 months |
| pip `PIP_NO_CACHE_DIR=0` disables the cache, `PIP_EXCLUDE=pip,x` excludes nothing, and `pip config list` prints URL userinfo; npm redacts it; git prints `insteadOf` credentials | probe, 2026-12-11 | every 12 months |
| gh pretty-prints and colours JSON on a pty; jq, npm, pip and cargo write byte-equal JSON to a pty and a pipe | probe, 2026-12-11 | every 12 months |
| curl `-d @file` strips CR and LF while `--data-binary` keeps the bytes; kubectl `--allow-missing-template-keys` defaults to true; `NO_COLOR` means "present and not empty, regardless of value" | curl manual page, kubectl get reference, no-color.org, read 2026-12-11 | every 12 months |

**Pinned defaults** (house decisions; override the `--format` values once in the `--format` `[[flag]]` row of `vocabulary.toml` and every other default once in the tool's stability document, with the reason; list a per-setting deviation as an `[[env_exception]]` row): config keys in snake_case so that the key equals the JSON key (SEAM-03); exactly `1 true yes on` and `0 false no off`, ASCII case-insensitive and untrimmed (06); an empty env value means unset, and `none` clears a default (07); the layer order flag > env > explicit file > project > user > system > default (10); bracket help tags `[env: X]`, `[config: a.b]`, `[default: v]`, `[merge: replace]` (16); the human `--format` value `plain` (21). cargo's `--config` above env is a recorded foreign deviation, not a defect.

## Variables and scope

`CHECKS=.claude/skills/cli-json-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/cli-json-reference/checks` when installed globally). The scripts need Python 3.11 and the standard library. For the probes: `BIN` the binary; `ECHO_SUB` one cheap offline read-only command whose `--format json` output shows the resolved value of the setting under test (a provenance or context command); `T` an empty scratch directory; `BOOL_ENV`, `ENUM_ENV` and `LIST_ENV` a boolean, an enum and a list env var from the tool's env table, with `FLAG` and `LIST_FLAG` the long flags they back (no dashes); `NO_ENV` a `_NO_` kill switch; `PARTNER` a flag that conflicts with `FLAG`; `DOCFLAG` and `DOCFLAG2` two flags that read a document; `JSON_CMD` one full command line in JSON mode; `DUMP` a command that prints config; `PATH_KEY` a path-valued config key; `BAD_LIST` a malformed list, path or spec value; `PREFIX` the tool's env prefix; `TOOL` its `[[tool]]` name; `VERSION` the X.Y.Z of the binary you ran; `SCRIPT` a Python argparse file.

- **Hermetic runs.** Every line that sets a variable starts with `env -i PATH="$PATH" HOME="$T"`, so no exported tool variable leaks in; run every other line from `$T` with `HOME="$T"` exported. Write config files only inside `$T`.
- **Usage code** means the runtime's usage code (FAM-VOC-10: 64, or 2 under argparse per PY-CLI-05). **Config-error exit** means 78 (EX_CONFIG).
- **Scope.** Rows bind the tools listed in the registry's `[[tool]]` table. A foreign tool checked with the same scripts gets `info:` lines, never findings. A tool that mirrors a third-party CLI argument for argument is exempt as a whole: leave it out of `[[tool]]`, so its hits print as `info:`, and name the mirrored CLI in the stability document.
- **absent.** A family tool that lacks the surface a row checks (no `--format`, no `--fields`) gets `absent:`, which is a finding when `vocabulary.toml` lists that surface for the tool.
- **Not in this file:** SEAM-12 (list merge mode) has no measured agent failure beyond one divergence in one measured CLI; SEAM-14 (`config why` provenance command) and SEAM-18 (`--no-config` and `--no-project` switches) are house features no measured foreign tool ships, so they add a command rather than correct a diff an agent writes, and the scripts in `checks/` defer their probes; SEAM-27 (one spelling across config, provenance, output and input) has no script in `checks/` and no adopter with all three schemas; SEAM-28 (CI output channels) is CONSIDER. SEAM-19 is a pointer. Each number above is retired from the shipped tables and not reused.

## Surface lint

Dump each tool, then lint the family's dumps together. A help walk does not recover `config_key` or `value_type`, so SEAM-01 derives from the long flag only and the `[config:]` half of SEAM-16 prints `did not run: SEAM-16 (field config_key lost)`. That line is never a pass: read the config schema for those halves.

```sh
# one dump per tool: help for a binary, argparse-ast for a script
python3 -I "$CHECKS"/surface_dump.py --extractor help --tool "$TOOL" --tool-version "$VERSION" --vocabulary vocabulary.toml --retirements retirements.toml -o a.json -- "$BIN"
python3 -I "$CHECKS"/surface_dump.py --extractor argparse-ast --tool "$TOOL" --retirements retirements.toml -o b.json "$SCRIPT"
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml --exemptions exemptions.toml a.json b.json
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| SEAM-01 | Name every env var that backs a setting `<PREFIX>_` plus the setting's name in upper case with `-` and `.` changed to `_`, taken from the config key path when the tool has sectioned config (`term.color` gives `PREFIX_TERM_COLOR`) and from the long flag otherwise, and list every other spelling as an `[[env_exception]]` row with a reason; foreign standards (`NO_COLOR`, `CI`, `OTEL_*`) go in the `foreign_env` list instead. | An agent derives `TOOL_LOG_LEVEL` from `--log-level` while one measured CLI reads `TOOL_LOG`, so the setting is silently ignored; that CLI breaks the rule 3 ways. cargo derives `CARGO_TERM_COLOR` from the key, not from `--color`. | `surface_lint.py`: no SEAM-01 line (it also reports an unprefixed var, an unlinked var equal to a derived name, and a stale exception row). | MUST |
| SEAM-02 | Give a different setting a different stem, and give one setting exactly one env name with the same type, list grammar and meaning as its flag, never a second alias such as `X` beside `DEFAULT_X`. | One measured CLI's `TOOL_CONFIG` is a telemetry file list while its `--config` names the project file. `AWS_REGION` against `AWS_DEFAULT_REGION` needs a precedence note forever. | `surface_lint.py`: no SEAM-02 line; then Read: stem-twin read, "Does setting the var have exactly the effect of passing the flag with that value?" | SHOULD |
| SEAM-16 | Generate `[env: PREFIX_X]`, `[config: a.b]`, `[default: v]` and, for a list, `[merge: replace]` in each flag's help from the one table that joins flag, env var and key, and read flag-backed env vars nowhere outside that table. | One measured CLI names an env var in 1 of 569 help rows and hand-codes fallbacks; another writes "Equivalent env var" in prose on 14 flags. Help is an agent's only discovery path. | `surface_lint.py`: no SEAM-16 line; source half: see block SEAM-16. | SHOULD |
| SEAM-20 | Declare `--format plain\|json` once as a root global with `--json` as its exact alias, exit with the usage code when the two contradict (`--json --format plain`), and after a failed parse take the output mode from the recovered matches, else from one bounded scan of the exact tokens `--json`, `--format json` and `--format=json` that stops at `--`. | One measured CLI is last-wins and its companion JSON-wins, and `tool bogus --json` printed text while `tool --json bogus` printed JSON. clap and click drop a `--json` after the first bad token, so only a bounded scan recovers it. | `surface_lint.py`: no SEAM-20 line; behaviour: see block SEAM-20; source: see block SEAM-16/20. | MUST |
| SEAM-21 | Name the human value of `--format` `plain`, never `text`. | aws `text` is tab-separated and gcloud `text` is flattened `key: value`, so the word names no format. 14 of 58 measured check scripts say `text` while their CLIs say `plain`. | `surface_lint.py`: no SEAM-21 line and no `absent: SEAM-21` note. | SHOULD |
| SEAM-22 | Make `-o/--output` take a destination path with `-` for stdout and never a format, make `--json` a switch that takes no value and means "emit JSON", and offer field selection only as `--fields <list>`. | Agents copy `kubectl -o json` and `az -o json`. One measured check script takes `--json FILE` as its input, so an agent passes nothing to it. A valued `--json` breaks the UX-AGENT-02 alias; a foreign `--json <fields>` (gh) is `info:`. | `surface_lint.py`: no SEAM-22 line; behaviour: see block SEAM-22. | MUST |
| SEAM-24 | Ship no embedded query or template flag (`--query`, `--jq`, `--template`, `--jsonpath`, `--go-template`, or a `--filter` or `--select` that takes a free-form expression), and make an unknown `--fields` name exit with the usage code naming it. | A query flag is a second public contract with shell-specific quoting and silent-empty failures: kubectl `--allow-missing-template-keys` defaults to true. Agents add `--jq` "for convenience". | `surface_lint.py`: no SEAM-24 line (it reports every `--filter` and `--select` by name: apply Read: expression test, and give an enumerated one an exemption row). `--fields` probe: see block SEAM-22. | SHOULD |

```sh
# SEAM-16/20 source: env reads outside the table module, and argv literals outside declarations, help text and tests
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' ':(glob)**/*.go' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -F -e "env::var(\"$PREFIX" -e "var_os(\"$PREFIX" -e "environ.get(\"$PREFIX" -e "environ[\"$PREFIX" -e "process.env.$PREFIX" -e "Getenv(\"$PREFIX" -e '"--json"' -e "'--json'" -e '"--format"' -e "'--format'" --
```

## Config schema lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| SEAM-03 | Spell each config key with the same words as its flag in one separator for every config file of the tool (snake_case, so the key equals the JSON key), with no two keys that collide once `-`, `_` and case are removed. | One measured CLI uses kebab keys in its project file and snake keys in its user config, so an agent cannot tell which one a file wants. cargo's schema holds 7 `-`/`_` collision pairs (`dev-dependencies` beside `dev_dependencies`). | `python3 -I "$CHECKS"/schema_lint.py --contract contract.toml --vocabulary vocabulary.toml`: no SEAM-03 line. | SHOULD |
| SEAM-04 | Express a negation in a config file as `x = false`, never as a `no_x` key, unless the flag is a `--no-x` with no positive twin, and let a `PREFIX_NO_X` var exist only as a documented kill switch on which `0` is falsy and leaves the feature on. | pip `no-cache-dir = false` means "cache on", a double inversion. pip `PIP_NO_CACHE_DIR=0` disables the cache, so a CI file that writes `0` to keep it loses it. | `schema_lint.py` (same invocation): no SEAM-04 line; kill-switch probe: see block SEAM-04. | SHOULD |

## Env and layer probes

No script in `checks/` runs these. Run each line in `$T`; a probe that cannot reach the resolved value offline is reported as `did not run`, never as a pass.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| SEAM-05 | Reject an invalid value in any env var or config file with the config-error exit and a message that contains the variable name (or the file and key), and never fall through to a lower layer: an unknown boolean or enum value fails, and a malformed list, path or spec value fails. | One measured CLI reads `TOOL_OFFLINE=banana` as false and another ignores a bad enum var, so a CI typo silently turns a setting off. npm `npm_config_loglevel=banana` exits 1 with no output. A message naming only the flag (`invalid value 'banana' for '--no-cache'`) sends the agent to argv. | see block SEAM-05. | MUST |
| SEAM-06 | Parse a boolean env var with a custom function in the resolver that accepts exactly `1 true yes on` and `0 false no off`, ASCII case-insensitive and untrimmed, and rejects everything else. | No two measured tools share a truthy set: one reads `y` as true, another as false and trims `" 1"` to on. The 8 literals are the set click, git, pip and both measured CLIs all accept. | see block SEAM-06. | SHOULD |
| SEAM-07 | Treat `VAR=` exactly like an unset var for every type, so an empty list env is no entries and never `[""]`, except for listed presence-class vars (`NO_COLOR`, `FORCE_COLOR`), and clear a default from env with the sentinel `none`. | Templated CI writes `VAR=`. pip calls empty "not false", npm true, git false; clap and commander treat it as a value; cargo fails with exit 101 on `CARGO_TERM_COLOR=`. | see block SEAM-07. | SHOULD |
| SEAM-08 | Resolve an env value before any conflict or requires check, so a set-but-false env twin never counts as the flag being present, and report a conflict only between two values of one layer, with the usage code. | uv issue #3000: `UV_SYSTEM_PYTHON=false` still raised `cannot be used with '--system'`. clap 4.6.10 and commander 15.1.0 still fire on `0`, `false`, empty and `1`; argparse and cobra with viper apply both settings. | see block SEAM-08. | MUST |
| SEAM-09 | Split a list env var on the OS path-list separator for paths and on `,` for every other list, with no escape syntax, and make the env list, the repeated flag and the file array resolve to the same list in one resolver, never in a parser-native env split. | cobra with viper gives `--lst a,b` as `[a b]` but `T_LST=a,b` as `["a,b"]`. Ecosystems split on whitespace (pip, click), JSON (pydantic-settings) or not at all (commander); pip `PIP_EXCLUDE=pip,x` excludes nothing. | see block SEAM-09. | SHOULD |
| SEAM-10 | Resolve every setting in the order flag > env > explicit file (`--config`, `PREFIX_CONFIG`) > project > user > system > default, and record each per-setting deviation as an `[[env_exception]]` row that provenance shows. | Agents invent private orders. A naive `flag ?? env ?? file` resolver passes a happy-path test and failed 31 of 32 layer subsets (SW-CLI-17). | Layer-subset sentinel test: for every non-empty subset of the layers (127 for 7), a distinct sentinel per layer; the effective value and its source are the highest layer's. Minimal form: see block SEAM-10. | SHOULD |
| SEAM-13 | Give every env-backed boolean a per-call off spelling `--no-x`, with the env value read by the resolver. | With `TOOL_OFFLINE=1` exported, 2 of 2 measured CLIs gave an agent no way to turn it off for one call: both reject `--offline=false`. | see block SEAM-13. | SHOULD |

```sh
# SEAM-04: zero.out equals unset.out (feature on); the =1 run turns it off
env -i PATH="$PATH" HOME="$T" "$BIN" "$ECHO_SUB" --format json > unset.out
env -i PATH="$PATH" HOME="$T" "$NO_ENV=0" "$BIN" "$ECHO_SUB" --format json > zero.out; cmp unset.out zero.out
env -i PATH="$PATH" HOME="$T" "$NO_ENV=1" "$BIN" "$ECHO_SUB" --format json
# SEAM-05: each exits 78 with the variable name on stderr; exit 0, or a message naming only the flag, is the finding
env -i PATH="$PATH" HOME="$T" "$BOOL_ENV=banana" "$BIN" "$ECHO_SUB"; echo "exit $?"
env -i PATH="$PATH" HOME="$T" "$ENUM_ENV=banana" "$BIN" "$ECHO_SUB"; echo "exit $?"
env -i PATH="$PATH" HOME="$T" "$LIST_ENV=$BAD_LIST" "$BIN" "$ECHO_SUB"; echo "exit $?"
# SEAM-06: the first 9 values resolve on or off; y and " 1" exit 78
for v in 1 0 true false yes no on off TRUE y ' 1'; do env -i PATH="$PATH" HOME="$T" "$BOOL_ENV=$v" "$BIN" "$ECHO_SUB" --format json; echo "[$v] exit $?"; done
# SEAM-07: cmp is silent, and the list resolves to no entries
env -i PATH="$PATH" HOME="$T" "$LIST_ENV=" "$BIN" "$ECHO_SUB" --format json > empty.out; cmp unset.out empty.out
# SEAM-08: the loop exits 0 three times with PARTNER effective from the flag; then the usage code
for v in 0 '' 1; do env -i PATH="$PATH" HOME="$T" "$BOOL_ENV=$v" "$BIN" "$ECHO_SUB" --"$PARTNER" --format json; echo "[$v] exit $?"; done
"$BIN" "$ECHO_SUB" --"$FLAG" --"$PARTNER"; echo "exit $?"
# SEAM-09: both runs resolve the list [a, b]; the empty value gives no entries (SEAM-07)
env -i PATH="$PATH" HOME="$T" "$LIST_ENV=a,b" "$BIN" "$ECHO_SUB" --format json
env -i PATH="$PATH" HOME="$T" "$BIN" "$ECHO_SUB" --"$LIST_FLAG" a --"$LIST_FLAG" b --format json
# SEAM-10: explicit.toml sets the setting to false. The first reports true with source env, the second false with source flag
env -i PATH="$PATH" HOME="$T" "$BOOL_ENV=1" "$BIN" --config "$T/explicit.toml" "$ECHO_SUB" --format json
env -i PATH="$PATH" HOME="$T" "$BOOL_ENV=1" "$BIN" --config "$T/explicit.toml" "$ECHO_SUB" --no-"$FLAG" --format json
# SEAM-13: reports false with source flag
env -i PATH="$PATH" HOME="$T" "$BOOL_ENV=1" "$BIN" "$ECHO_SUB" --no-"$FLAG" --format json; echo "exit $?"
```

## Output and document probes

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| SEAM-15 | Print `<redacted>` for secret-named keys, schema-marked secrets and URL userinfo and query in every config dump (provenance, `config list`, context, shadowed values, debug logs), in plain and in JSON. | One measured CLI's provenance command redacted the header and printed `https://user:pw123@otel.example/v1`; git prints `insteadOf` credentials and pip `config list` prints `u:pw789@p.example`. npm redacts both, so the rule is satisfiable. | Canary probe: see block SEAM-15. | MUST |
| SEAM-17 | Resolve a relative path from a file against the declaring file's directory and one from a flag or env var against the cwd, and emit each path in the class JDOC-NAME-25 declares for its field. | One measured CLI echoed `"config_path": "proj/tool.toml"`, a relative path in a machine-local field, and a file value resolved against the caller's cwd silently points elsewhere. cargo, npm, ruff and docker emit absolute paths, so only a declared class decides. | see block SEAM-17; the machine-local class: Read the schema description of each path field. | SHOULD |
| SEAM-23 | Write the same `--format json` stdout bytes to a pty and to a pipe, with no ESC byte unless `--color always` is given: machine mode resolves `--color auto` to off. | One measured CLI and gh colour JSON on a pty (`ESC[1;34m"schema_version"`), so `jq` and `json.loads` fail in every harness that allocates a pty. jq, npm, pip and cargo pass, so the rule costs nothing. | see block SEAM-23; a timeout is a finding. | MUST |
| SEAM-26 | Hash, sign, digest or embed exactly the bytes read from a document flag: no trim, no newline or BOM stripping, no re-serialisation. | curl `-d @file` strips CR and LF while `--data-binary` does not; a predicate trimmed before signing fails verification later, with no error at sign time. | see block SEAM-26. | MUST |

```sh
# SEAM-15: plant CANARY-TOKEN-7f3a under a token-named key and https://u:CANARY-PW@h/x?token=CANARY-Q as a URL value in a user config file in $T; repeat per config-printing command; every count is 0
env -i PATH="$PATH" HOME="$T" "$BIN" "$DUMP" --format json > d1.out 2>&1; env -i PATH="$PATH" HOME="$T" "$BIN" "$DUMP" > d2.out 2>&1
grep -c -F -e CANARY d1.out d2.out
# SEAM-17: the first resolves the key to $T/proj/d; the sample lint reports no JDOC-NAME-25 line
mkdir -p "$T/proj" "$T/other"; printf '%s = "d"\n' "$PATH_KEY" > "$T/proj/cfg.toml"
cd "$T/other" && "$BIN" --config "$T/proj/cfg.toml" "$ECHO_SUB" --format json
cd "$T" && "$BIN" --config proj/cfg.toml "$ECHO_SUB" --format json > paths.json
python3 -I "$CHECKS"/json_sample_lint.py --tool "$TOOL" --vocabulary vocabulary.toml paths.json
# SEAM-22: o.out stays empty (a file named json, or an error naming -o as a path); --fields zz-nope exits with the usage code naming zz-nope
"$BIN" "$ECHO_SUB" -o json > o.out; echo "exit $?"; wc -c o.out
"$BIN" "$ECHO_SUB" --fields zz-nope; echo "exit $?"
# SEAM-20: both contradictions exit with the usage code; each error run prints exactly one JSON document with `schema_version` on stdout and exits the usage code
"$BIN" "$ECHO_SUB" --json --format plain; echo "exit $?"; "$BIN" "$ECHO_SUB" --format plain --json; echo "exit $?"
"$BIN" zz-no-such-command --json; echo "exit $?"
"$BIN" "$ECHO_SUB" --zz-no-such-flag --format json; echo "exit $?"
"$BIN" zz-no-such-command --format=bad; echo "exit $?"   # SEAM-20: this line and the next print no JSON
"$BIN" zz-no-such-command -- --json; echo "exit $?"
# SEAM-23 (util-linux script; on macOS use script -q pty.out sh -c): cmp is silent and the ESC count is 0
GH_PAGER=cat PAGER=cat timeout 30 script -qec "$JSON_CMD 2>/dev/null" /dev/null < /dev/null | tr -d '\r' > pty.out
sh -c "$JSON_CMD" > pipe.out; cmp pty.out pipe.out; tr -d -c '\033' < pipe.out | wc -c
# SEAM-26: the digest the tool records equals the sha256sum line (shasum -a 256 on macOS)
printf '{"b":1,\r\n"a":2}\r\n' > d.json; sha256sum d.json; "$BIN" "$ECHO_SUB" --"$DOCFLAG" d.json --format json
```

## Source screens

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| SEAM-11 | Declare every flag that a lower layer can also set as optional with no parser default and no parser env binding (`Option<T>`, never `default_value_t` or `env =`; no commander `.env()`, click `envvar=` or argparse `default=os.environ...`), and apply the default once in the one resolver that returns the value and its source. | A parser default makes the flag always present, so env and files never win and provenance cannot say `default`. A parser env binding covers 2 of 7 layers and fails each of SEAM-05, 07, 08, 09 and 13 on clap and commander (measured). | see block SEAM-11; each hit on an argument the env table or a config schema also sets is a finding. | SHOULD |
| SEAM-25 | Make a flag that reads a document take `PATH` with `-` for stdin, never `@file`, `file://` or inline JSON (a small `--<thing>-json` excepted), and refuse a second stdin reader in one call with the usage code. | Agents bring curl's `@` and aws's `file://` habits, and `generate \| tool --metadata -` on a path-only flag created a file named `-`. | see block SEAM-25; then Read: producer-pipe test, "Would a CI one-liner need a temp file to use this flag?" | SHOULD |

```sh
# SEAM-11: default=None passes; any other hit on a lower-layer setting is a finding, and conflicts_with beside an env binding is also SEAM-08
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' ':(glob)**/*.go' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -E -e 'default_value' -e 'env *= *"' -e '[(,] *env *[,)]' -e '\.env\(' -e 'envvar *=' -e 'auto_envvar_prefix' -e 'default *= *os\.environ' -e '\.default\(' -e 'BindEnv' -e 'AutomaticEnv' --
# SEAM-25: any hit in argument handling is a finding (a URL operand that must accept file:// is not)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' ':(glob)**/*.go' \
  | xargs -0 -r grep -H -n -F -e "strip_prefix('@')" -e "starts_with('@')" -e 'startswith("@")' -e "startswith('@')" -e 'file://' --
# SEAM-25 behaviour: s.out equals f.out; two stdin readers exit with the usage code naming both flags
"$BIN" "$ECHO_SUB" --"$DOCFLAG" - < d.json > s.out; "$BIN" "$ECHO_SUB" --"$DOCFLAG" d.json > f.out; cmp s.out f.out
"$BIN" "$ECHO_SUB" --"$DOCFLAG" - --"$DOCFLAG2" - < d.json; echo "exit $?"
```

## Judgment tests

A finding from a test reports as `unverified: reading heuristic SEAM-NN`.

| Test | Question | How to answer | Passes | Fails |
|---|---|---|---|---|
| Stem-twin read (SEAM-02) | Does setting the var have exactly the effect of passing the flag with that value? | 1. Put the flag's help sentence beside the var's documentation. 2. Compare the type, the list grammar and the object it changes. 3. Any difference: rename one, or record an `[[env_exception]]` row. | `PREFIX_OFFLINE=1` and `--offline` both stop network access. | `PREFIX_CONFIG` lists telemetry files while `--config` loads the explicit config layer. |
| Producer-pipe test (SEAM-25) | Would a CI one-liner need a temp file to use this flag? | 1. Write `producer \| tool CMD --flag -`. 2. Run it. 3. A temp file is needed, or a file named `-` appears: finding. | `sbom-gen \| tool attach --predicate -` reads stdin. | `--metadata` takes a path only, so the pipe writes a file named `-`. |
| Expression test (SEAM-24) | Does this `--filter` or `--select` take a language, or a closed set? | 1. Read the help example and the parser. 2. A key from a listed set, or a rule code, is closed. 3. Operators, paths or templates: finding. | ruff `--select E501` and docker `--filter name=x`: listed keys. | `--filter '.items[] \| select(.ok)'`: a jq program. |

## Wrong and right

clap 4 derive, a setting that env and files can also set:

```rust
#[arg(long, env = "TOOL_OFFLINE", conflicts_with = "remote")] offline: bool, // wrong: TOOL_OFFLINE=0 trips the conflict
#[arg(long, default_value_t = 4)] jobs: u32,                                  // wrong: env and files can never win
#[arg(long, overrides_with = "no_offline")] offline: bool,                    // right: no parser env binding
#[arg(long)] no_offline: bool,                                                // right: the per-call off spelling
#[arg(long)] jobs: Option<u32>,                                               // right: the resolver applies 4 and says "default"
```

Python resolver, a boolean env var:

```python
# wrong: " 1" on, banana off
offline = os.environ.get("TOOL_OFFLINE", "").strip().lower() in ("1", "true", "y")
raw = os.environ.get("TOOL_OFFLINE", "")
if raw == "":
    offline = None  # right: empty is unset
elif raw.lower() in ("1", "true", "yes", "on", "0", "false", "no", "off"):
    offline = raw.lower() in ("1", "true", "yes", "on")
else:  # exit 78
    raise ConfigError(f"TOOL_OFFLINE: expected 1 true yes on 0 false no off, got {raw!r}")
```

argparse, the output flags:

```python
# wrong: -o picks a format, and the word is text
p.add_argument("-o", "--output", choices=["text", "json"])
p.add_argument("--json", metavar="FILE")  # wrong: --json reads input
p.add_argument("--format", choices=["plain", "json"])  # right: one selector
p.add_argument("--json", action="store_true")  # right: alias; with --format plain, exit 2
# right: a destination, - is stdout
p.add_argument("-o", "--output", type=pathlib.Path, metavar="PATH")
```

## What agents get wrong here

Ranked by how often each class showed up in the measured CLIs, scripts and parsers; the ranking is a judgment from probe and audit frequency.

1. **Habit transfer.** `--json` after the subcommand on the error path (SEAM-20); `-o json` from kubectl and az (22); `--format text` (21); `@file` and `file://` from curl and aws (25); `--offline=false` to undo an exported var (13); `--jq` or `--query` "for convenience", and `--json FILE` or `--json <fields>` from gh (24, 22).
2. **Derived-name guess.** Writing an env name from prose instead of from the key or flag (SEAM-01); reusing a stem for a different setting or adding a `DEFAULT_` alias (02); `max-count` in one file and `max_count` in another (03). Before setting a var as a caller, read it from `"$BIN" --help` (the `[env:]` tags of SEAM-16).
3. **Parser-convenience misuse.** `#[arg(env = ..., default_value = ...)]`, commander `.env()`, click `envvar=`, argparse `default=os.environ.get(...)` (SEAM-11); an env binding beside `conflicts_with` (08); clap `overrides_with` on an env-bound flag (13); a hand argv scan for `--json` on every path (20); a private layer order (10).
4. **Lenient value parsing.** Trusting click's documented "unknown means false" or clap `FalseyValueParser` (SEAM-06); parsing `NO_COLOR` as a boolean or `VAR=` as false or `[""]` (07); ignoring a bad enum or malformed list (05); splitting a list env differently from its flag (09); writing `PREFIX_NO_X=0` and expecting "on" (04).
5. **Presentation leaks into data.** Colouring JSON when stdout is a tty (SEAM-23); trimming or re-serialising a document before signing it (26); echoing the relative path the user typed into a machine-local field (17).
6. **Ambient state on the caller side.** An exported var that cannot be turned off for one call (SEAM-13), or a poisoned value that breaks an explicit flag (05). As a caller, list `env` for the tool prefix at session start and run probes under `env -i`.
7. **Partial redaction.** Redacting by key name and missing URL userinfo in a config dump (SEAM-15).
