---
title: Family flag and field vocabulary
summary: FAM-VOC rows for the one registry file, one type and one meaning per flag name, forbidden synonyms, short-letter policy, -v, --force, --config and --project, lock flags, the usage exit class, value names, -C, --no-input, boolean --dry-run, and the JSON words digest, kind and version, with the surface, sample and schema lints, binary probes and reading heuristics that decide them
---

# Family flag and field vocabulary

Owns which word names which concept across a family of tools: long flag names and their types, short letters, value names, the standard flags and their forbidden synonyms, the JSON key words `digest`, `kind`, `type`, `status` and `version`, key suffixes, the usage exit class, and the registry file `vocabulary.toml` that pins all of them. Rows FAM-VOC-01 to 26. What value a flag takes (`<DURATION>`, lists, negation) is `value-grammar.md`; operands, verbs and the `--check` exit (ARGS-CMD-15) are `command-shape.md`; renames, retired spellings and short-letter reassignment are `surface-evolution.md`; key case, timestamps, byte counts, digest grammar, `$ref` typing and the `type` discriminator (JDOC-NAME-06) are `naming-and-encoding.md`; the finding record and the error envelope are `document-shape.md`; the shape marker is `versioning.md`; `--format`, `-o` as destination only (SEAM-22) and env names are `flag-env-config.md`; the scripts and `exemptions.toml` are `checks.md` (this skill's siblings). In the shipped sets, `-h` and `--version` are UX-CLI-02 and UX-CLI-08, one letter per long name within a tool and global flag position are UX-CLI-12, prefix abbreviation is UX-CLI-11, the meaning of `--force` and `--yes` is UX-ACT-17, `--dry-run` behaviour is UX-ACT-13, and `--format json` as the one selector is UX-AGENT-02. The usage numbers come from the language sets: 64 under EXIT-03, GO-CLI-05 and TS-CLI-01, 2 under argparse per PY-CLI-05.

Scope: every row binds family tools, the ones `vocabulary.toml` lists under `[[tool]]`. A foreign tool audited with the same scripts gets `info:` lines, never findings, because its words are the natural words of another domain (cargo `--package`, git `grep --threads`, pip `--user`). A document whose format a third-party spec defines is exempt as a whole through `[json].mirrors`, never key by key. An existing flag or key that breaks a row passes only through an `[[exemption]]` row in `exemptions.toml`, and that file never suppresses a UX-CLI, UX-ACT, UX-TEXT, UX-AGENT or language-set finding.

Contents: [Dates and versions](#dates-and-versions) · [Running the checks](#running-the-checks) · [Registry lint](#registry-lint) · [Surface lint](#surface-lint) · [Binary probes](#binary-probes) · [Sample and schema lint](#sample-and-schema-lint) · [Diff gate and reading heuristics](#diff-gate-and-reading-heuristics) · [The registered vocabulary](#the-registered-vocabulary) · [Judgment tests](#judgment-tests) · [Wrong and right](#wrong-and-right) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

| Fact | Source and date | Re-check |
|---|---|---|
| Spelling and short-letter census of 24 tools: 16 measured from `--help` (git 2.43.0, gh 2.105.0, cargo 1.100.1, uv 0.13.9, pip 26.3, npm 11.20.0, docker 29.10.0, curl 8.5.0, jq 1.7, ruff 0.17.5, rustup 1.29.3, GNU tar 1.35, GNU make 4.3, rg 15.0.0, and 2 measured Rust CLIs), 8 read from reference pages (kubectl, helm, terraform, go, aws, gcloud, az, deno) | measured and read 2026-12-11 | 12 months, or a major release of a tool a row cites |
| `-v` prints the version in git 2.43.0, npm 11.20.0, docker 29.10.0, make 4.3 and rustup 1.29.3; `npm ls -v` prints `11.20.0` at exit 0 | measured 2026-12-11 | each major of those tools |
| `--frozen`: cargo 1.100.1 means `--locked --offline` (cargo-build docs; `build --frozen` exits 101 on a stale lock); uv 0.13.9 `sync --frozen` exits 0 on a stale lock | measured, docs read 2026-12-11 | each uv minor (uv is pre-1.0) |
| Valued `--version` in cargo `install` and helm `install`; valued `--dry-run` in kubectl (`none\|server\|client`) and helm (`[=client\|server]`) | cargo measured; kubectl and helm pages read 2026-12-11 | 12 months |
| cargo 1.100.1 exits 1, 101 and 101 for three argument rejections; exit 2 means findings in git 2.43.0 `diff --check` and a crash in pip 26.3 | measured 2026-12-11 | 12 months |
| Usage code 64 is sysexits `EX_USAGE` (FreeBSD sysexits(3) marks the codes deprecated, retained for compatibility); argparse exits 2 | man page read 2026-12-11; stable | when a language set changes its code |
| 7 of 18 measured foreign published schemas carry `_url` properties without `format: uri` | measured 2026-12-11 | 12 months |
| Not verified, cited by no row: GNU option-table rows for `dry-run`, `jobs`, `output`, `verbose`, `version` and `recursive`; gcloud's `-v`; deno's letters | census gap, 2026-12-11 | verify before citing |

No ecosystem majority exists for `-f`, `-n`, `-o`, `-i`, `-p`, `-l` or `-c` (`-f` splits 4:4 between force and file, `-n` has 15 meanings), and no surveyed tool ships a machine registry of its letters. Every binding below is therefore a house default.

**Pinned defaults** (an adopter overrides each once, in its `vocabulary.toml` row, and records why there): the registry file name and tables (FAM-VOC-01); the letter policy, `-n` for `--dry-run`, `-c` bound-weak, and `-f -i -l -W -?` reserved (04b); no short on `--force` (06); `--config` for the tool's file and `--project` for the project's (07); Cargo's `--locked` and `--frozen` (09); `-C/--directory` (22); `--no-input` (23); `--limit`, `--include`, `--exclude`, `--tag` and a reserved `--profile` (24); a switch-typed `--dry-run` with `--dry-run-mode` (26); the ban on a valued `--version` below the root (02), a family choice against cargo and helm.

## Running the checks

`CHECKS=.claude/skills/cli-json-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/cli-json-reference/checks` when installed globally). The scripts need Python 3.11 and the standard library. `BIN` is a family binary, `TOOL` its `[[tool]] name` in `vocabulary.toml`, and `VERSION` the X.Y.Z of the binary you ran, `SUB` one command path word, `STUB` a dummy operand, `SCRIPT` a Python argparse file, `SAMPLE` a captured JSON document, `BASE` the base ref of the change. Lint every family dump in one run: rows 02, 07, 12 and 26 compare across tools.

```sh
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml
# one dump per tool: help for a binary, argparse-ast for a script
python3 -I "$CHECKS"/surface_dump.py --extractor help --tool "$TOOL" --tool-version "$VERSION" --vocabulary vocabulary.toml --retirements retirements.toml -o a.json -- "$BIN"
python3 -I "$CHECKS"/surface_dump.py --extractor argparse-ast --tool "$TOOL" --retirements retirements.toml -o b.json "$SCRIPT"
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml --exemptions exemptions.toml a.json b.json
python3 -I "$CHECKS"/json_sample_lint.py --tool "$TOOL" --vocabulary vocabulary.toml --exemptions exemptions.toml "$SAMPLE"
python3 -I "$CHECKS"/schema_lint.py --contract contract.toml --vocabulary vocabulary.toml --exemptions exemptions.toml
```

Each exits 0 clean, 1 on findings, 2 on a usage error or a malformed registry. A row that needs the registry and has none prints `did not run: FAM-VOC-NN (registry)`, and a field the help walk cannot read prints `did not run: FAM-VOC-NN (field NAME lost)`: neither is a pass. A reading heuristic reports `unverified: reading heuristic FAM-VOC-NN`.

## Registry lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| FAM-VOC-01 | **pinned** Pin the family vocabulary in one `vocabulary.toml` at the root of the repository that owns the family, copied from `$CHECKS/vocabulary.toml`, with the `[[tool]]`, `[[flag]]`, `[[short]]`, `[[term]]`, `[kind]` and `[exit.usage]` tables beside the sibling `[json]` and `[json.presence]` tables, and keep exemptions and acknowledged breaks in `exemptions.toml` and `ledger.toml`. | A prose glossary cannot gate a change: one measured CLI grew 17 `identifier` keys beside 14 `package` keys with no gate. None of 24 surveyed tools ships a machine registry of its letters (kubectl's table is prose), and three "one registry file" rules in one program produced three file names. | `surface_lint.py --vocabulary vocabulary.toml` with no dump: no FAM-VOC-01 line (a `[[flag]]` short without its `[[short]]` row, or the reverse). An unknown key, an uncompilable `forbidden` regex or an `[exit.usage].class` that differs from the per-runtime codes exits 2. | SHOULD |
| FAM-VOC-25 | Before binding a short letter that the template's `[[short]]` table does not already bind (`bound`: `-h -V -v -q -j -o -g -y -u -n -C`; `bound-weak`: `-c`), run the letter census, and register the letter `reserved` or `local` with a `why`, never `bound`, when two of git, curl, docker, kubectl, cargo and uv give it another meaning. | 13 letters (`-f -n -o -i -p -c -l -A -C -e -t -d -r`) carry 4 to 10 meanings each across 24 tools, and a bound letter that contradicts the agent's prior costs a wrong call, not a parse error. | `surface_lint.py --vocabulary vocabulary.toml`: no FAM-VOC-25 line (a bound or bound-weak letter outside the core set with an empty `why`). Read: letter census, "do two of the six reference tools disagree with this meaning?" | SHOULD |

## Surface lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| FAM-VOC-02 | Give one long flag name one value type and one meaning on every command of every family tool, matching its `[[flag]].type` where registered, never declare a valued flag under a root switch's name (`--version`) or a registered switch as valued (`--dry-run`), and record foreign precedent such as cargo `install --version` as an exemption row, never as a rename. | Agents copy flags between tools: 2 of 2 measured sibling Rust CLIs use `--config` for opposite files and `--index` for a directory against a URL, and one ships `--description` as a switch on one command and a string on another. The `--version` ban goes against cargo and helm because agents type `--version` as the root probe. | `surface_lint.py` over all family dumps in one run: no FAM-VOC-02 line. | MUST |
| FAM-VOC-03 | Never use a registered forbidden synonym as a long flag, a flag alias (hidden included) or a JSON key in a family tool: `[[flag]].forbid` lists literal long names, `[[term]].forbidden` lists anchored key regexes. | Two spellings for one concept double what an agent must guess (`--threads` against `--jobs`, `--out` against `--output`, `pinned` against `digest`). The first run over one measured family hit `package` 14 times, `pinned` 15, `action` 9 and `created` 120. | `surface_lint.py`, `json_sample_lint.py` and `schema_lint.py`: no FAM-VOC-03 line. A help walk misses hidden aliases: dump from the parser model for that half. | MUST |
| FAM-VOC-04b | **pinned** Bind a short letter in a family tool only as `vocabulary.toml` lists it (a `bound` or `bound-weak` letter to its registered long name, a `local` letter to the one long name its tool registers), never bind a `reserved` letter (`-f -i -l -W -?`), and give every dangerous-tier row (`-n -o -i -p -c -l -A -C`) a `why` that names its competing meanings. | One measured CLI binds 5 letters on one command each (`-f -j -s -d -u`), each a collision for any later use. `-i` is interactive, include or ignore-case in 9 surveyed tools and `-l` is a label or selector in 5, so a family `-i` or `-l` misfires on the agent's guess. | `surface_lint.py --vocabulary vocabulary.toml`: no FAM-VOC-04b line. | SHOULD |
| FAM-VOC-06 | **pinned** Give `--force` no short letter. | A destructive override stays spelled out (Fuchsia CLI guidance: irreversible actions take long names only). `-f` is force in 4 surveyed tools and a file in 4, and one measured CLI's `-f` worked on 1 of its 6 `--force` commands. | `surface_lint.py`: no FAM-VOC-06 line. | SHOULD |
| FAM-VOC-07 | **pinned** Use `--config` only for the tool's own configuration file and `--project` only for the project file or directory, with the same meaning in every family tool, and apply the whose-file test before naming any file-path flag. | 2 of 2 measured sibling Rust CLIs use the same `--config` for opposite files, and one spends its `*_CONFIG` env var on a third meaning. Foreign priors differ again: docker `--config` is a directory and kubectl's file flag is `--kubeconfig`. | `surface_lint.py` over all family dumps: no FAM-VOC-07 line (first help sentences differ across tools, or the type is not a path). Read: whose-file test, "does this flag point at the tool's file or the project's?" | SHOULD |
| FAM-VOC-12 | Give one flag name one value name within a tool and across the family, from a closed set per concept (`PATH` unless help names a stricter `DIR` or `FILE`, `WHEN` for `--color`, `N` for counts), and use a framework type name (pflag's lowercase `string`, `int`, `bool`) only where the framework cannot set a value name, through an exemption row. | One measured CLI shows `--output` as `DIR`, `DIRECTORY`, `OUTPUT` and `PATH`, and its sibling spells `--color <COLOR>` against `<WHEN>`, so an agent reads one flag as four. cobra and pflag print a type name (`string`, `int`) by default. | `surface_lint.py`: no FAM-VOC-12 line. | SHOULD |
| FAM-VOC-22 | **pinned** Spell a working-directory change `--directory <DIR>` with `-C` bound to it unless the tool already binds `-C` to another flag (then record the letter in an exemption row), and never use `--cwd`, `--chdir`, `--working-dir` or a positional directory. | `-C`, `--directory` or `-chdir` appear in 7 of 24 surveyed tools (git, make, tar, go, uv, terraform, nightly cargo) and `--cwd` in none; with no registry row, each new tool invented its own. uv 0.13.9 spends `-C` on `--config-setting`. | `surface_lint.py`: no FAM-VOC-22 line. `surface_lint.py` does not decide the free-letter half: a `--directory` without `-C` on a command where no flag binds `-C` is a finding. | SHOULD |
| FAM-VOC-24 | **pinned** Use the registered spellings for the remaining common concepts: `--limit N` (an integer, never `-n`), `--include` and `--exclude` (repeatable globs, no short), `--tag` only for a registry tag, and `--profile` only with its one meaning declared in the tool's registry row. | `--exclude` appears in 6 of 16 measured tools and `--include` in 5. `--profile` means a build profile in cargo, a toolchain profile in rustup, a credentials profile in aws and a pprof capture in kubectl. | `surface_lint.py`: no FAM-VOC-24 line; a shipped `--profile` needs an exemption row whose reason names its meaning. | SHOULD |
| FAM-VOC-26 | **pinned** Keep `--dry-run` a switch in every family tool, and spell a client or server mode `--dry-run-mode <client\|server>` in a tool that mirrors a Kubernetes API. | kubectl and helm type `--dry-run` as a string and the 9 other measured tools as a switch, so `--dry-run=client` copied from kubectl breaks FAM-VOC-02 across the family. | `surface_lint.py`: no FAM-VOC-26 line. | SHOULD |

## Binary probes

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| FAM-VOC-05 | Bind `-h` only to `--help`, `-V` only to `--version`, and `-v` only to a countable, value-less `--verbose`, and make a family tool that binds no `-v` reject it with the runtime's usage code instead of printing the version. | `-v` prints the version in git, npm, docker and make, and `npm ls -v` printed `11.20.0` at exit 0 instead of a verbose listing. A guessed `-v` must give a parse error or more detail, never a silent other meaning. A missing `-V` is UX-CLI-08's finding, not this row's. | `surface_lint.py`: no FAM-VOC-05 line; see block FAM-VOC-05. | MUST |
| FAM-VOC-09 | **pinned** Give `--locked` Cargo's meaning (a missing or changing lock writes nothing and exits the pending-work or an error code, with the network kept), keep `--offline` independent of it, and ship `--frozen` only as Cargo's alias for `--locked --offline` or not at all. | `--frozen` has three meanings: cargo "`--locked` plus `--offline`", uv "skip the freshness check" (`uv sync --frozen` exited 0 on a stale lock), and one measured CLI "network still reachable". An agent that knows cargo reads `--frozen` as hermetic. | `surface_lint.py`: no FAM-VOC-09 line (a `--frozen` help without both `locked` and `offline`); see block FAM-VOC-09. Read: lock-meaning test, "does a `--frozen` run still reach the network or write the lock?" | SHOULD |
| FAM-VOC-10 | Treat exit codes 2 and 64 as one usage class in family binaries: record `[exit.usage]` per runtime (64 for Rust, Go, Node and Swift, 2 for Python argparse), make every rejection path (unknown flag, bad flag value, unknown command, missing operand) exit the runtime's code with empty stdout (in machine mode, stdout holds only the UX-AGENT-03 error document, JDOC-SHAPE-30) and a bad env value exit 78 (SEAM-05), and branch wrappers, CI steps and agent skills on class membership, keying a foreign tool on `(tool, code)`. | Two validation layers in one tool answer differently: cargo 1.100.1 exits 1, 101 and 101 for three rejections. A foreign 2 means findings (git `diff --check`) or a crash (pip), so a branch on the bare number retries a usage error unchanged. | see block FAM-VOC-10. | SHOULD |
| FAM-VOC-23 | **pinned** Give every command that can prompt a `--no-input` switch with no short that never reads a prompt and, when an answer is missing, exits the runtime's usage code naming the flag that supplies it, and never merge or alias it with `--yes`. | Agents run without a TTY, so a prompt is a hang until the harness kills it. The concept has five spellings in five tools (pip `--no-input`, terraform `-input=false`, aws `--no-cli-auto-prompt`, az `--yes`, gcloud `--quiet`); clig.dev lists `--no-input` apart from `--yes`. | `surface_lint.py`: no FAM-VOC-23 line (a command with `--yes` and no `--no-input`); see block FAM-VOC-23. | SHOULD |

Run each block from an empty scratch directory with `HOME` pointed at an empty directory and `NO_COLOR=1`. `EFLAG` is an enum flag, `EVAR` an enum env var, `LOCK` the lockfile of a stale-lock fixture, `PSUB` a command that can prompt. A command that needs a workspace exits its own code: stub the workspace first, never read that code as a pass.

```sh
# FAM-VOC-05: exit 0 with a NAME SEMVER line on stdout is the finding; a usage exit or verbose output passes
"$BIN" -v 2>/dev/null; echo "exit $?"
"$BIN" "$SUB" -v "$STUB" 2>/dev/null; echo "exit $?"
# FAM-VOC-09: the two cksum lines must match and the exit must be the pending-work or an error code, never 0
cksum "$LOCK"; "$BIN" "$SUB" --locked; echo "exit $?"; cksum "$LOCK"
# FAM-VOC-10: each line prints nothing, then the runtime's usage code; the env line prints 78. SUB on line 4 needs a required operand
"$BIN" --zz-bogus 2>/dev/null; echo "exit $?"
"$BIN" "$SUB" --"$EFLAG"=zz-bogus 2>/dev/null; echo "exit $?"
"$BIN" zz-bogus-cmd 2>/dev/null; echo "exit $?"
"$BIN" "$SUB" 2>/dev/null; echo "exit $?"
env "$EVAR"=zz-bogus "$BIN" "$SUB" 2>/dev/null; echo "exit $?"
# FAM-VOC-10: a hit that does not read the code from [exit.usage] is the finding, unless it keys a foreign tool on (tool, code)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' \
  | xargs -0 -r grep -H -n -E -e 'returncode *(==|!=) *(2|64)' -e 'exit_code *(==|!=) *(2|64)' -e '[$][?] *-(eq|ne) *(2|64)' -e 'returncode in ' --
# FAM-VOC-23: must exit the usage code before the timeout (124 is the finding); timeout is GNU or busybox, gtimeout on macOS
timeout 5 "$BIN" "$PSUB" --no-input </dev/null; echo "exit $?"
```

## Sample and schema lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| FAM-VOC-15 | Key a content address `digest` when the object is the addressed thing and `<role>_digest` (`manifest_digest`, `layer_digest`) when it points at another, so that no digest-shaped string sits under any other key. | One measured CLI spells one concept `pinned`, `digest`, `manifest_digest`, `layer_digest` and `sha256`, while its sibling types 43 of 43 digests one way. A name-only lint misses `pinned`; the value test catches it. | `json_sample_lint.py`: no FAM-VOC-15 line (a string matching the JDOC-NAME-22 grammar under a key that does not match `(^\|_)digest$`). | SHOULD |
| FAM-VOC-16 | Use `type` for a variant tag (JDOC-NAME-06), `status` for an outcome, and `kind` only for the one taxonomy the tool manages, declared in `[kind].values`, and for `error.kind`, and never key any of them `action`, `event` or `state`. | One measured CLI uses `action`, `event`, `kind` and `state` for variant and lifecycle, and spends `kind` on artifacts and on a registry entry's type in one document. Without the `error.kind` carve-out every conforming error document fails; cargo `targets[].kind` shows why the taxonomy must be declared. | `json_sample_lint.py --vocabulary vocabulary.toml`: no FAM-VOC-16 line (a `kind` value outside `/error/kind` that is not in `[kind].values`). With `[kind].values = []` the script prints `did not run: FAM-VOC-16 (registry)`: then every `kind` key outside `/error/kind` is a finding by reading. | SHOULD |
| FAM-VOC-20 | Keep the key-suffix contract: `_id` an opaque system-assigned id, `_name` a leaf label unique in its namespace, `_ref` an object that points at a record, `_url` an http(s) URL with `format: uri`, `_uri` any scheme, and `_path` or `_dir` a `$ref` to the family's path definition (path classes are JDOC-NAME-25's). | A suffix is a type promise an agent acts on without opening the schema. 7 of 18 measured foreign schemas carry `_url` without `format: uri`, and AIP-140 splits `uri` from `url`. | `schema_lint.py --contract contract.toml --vocabulary vocabulary.toml`: no FAM-VOC-20 line. | SHOULD |

## Diff gate and reading heuristics

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| FAM-VOC-13 | Before adding a flag, a short letter or a JSON key, run the same-concept test against the registry and the sibling tools, and add or cite its `vocabulary.toml` row in the same change. | Synonyms enter one reasonable name at a time, and no off-the-shelf linter checks synonym agreement across tools (buf and the AIP linters check case and structure only). Synonym invention is the most frequent agent failure in this topic. | see block FAM-VOC-13. Read: same-concept test, "does an existing name already carry this concept?" | SHOULD |
| FAM-VOC-18 | Use a bare `version` key only when the object has one versioned subject, and qualify it otherwise (`tool_version`, `package_version`); the document marker is JDOC-EVO-01's. | One measured CLI's context document puts the tool version under a bare `version` beside package data, and an agent reads it as the package version. Kubernetes-heavy training data puts `version` and `kind` everywhere. | Read: which-version test, "which thing does this `version` version?", for every bare `version` key in samples and schemas. | SHOULD |

```sh
# FAM-VOC-13: a changed schema or committed surface dump with no vocabulary.toml in the list: check each new name against the registry
git diff --name-only "$BASE" -- vocabulary.toml ':(glob)**/surface.json' ':(glob)**/*.schema.json'
```

Not in this file: FAM-VOC-11 (gate polarity of check scripts) binds the scripts this skill ships, which their own test suite checks, and the `--must-only` and `--strict` registry rows carry the two meanings; FAM-VOC-14 (`identifier` for a package reference) is domain-specific, so enable the commented `identifier` `[[term]]` row in the template and FAM-VOC-03 reports `package`, `pkg`, `ref` and `reference`; FAM-VOC-19 (one concept per domain term) has no check of its own, and FAM-VOC-02, 03 and 13 catch its failures. FAM-VOC-04a is UX-CLI-12, 17 is JDOC-SHAPE-23, 08 is retired in favour of UX-ACT-13 and ARGS-CMD-15, and 21 was never minted (SEAM-22). The numbers stay reserved.

## The registered vocabulary

The template's flag rows, the defaults every adopter starts from. Types are the family's; value grammar is `value-grammar.md`'s. Adding a short to a row with none needs a registry change.

| Name | Type and meaning | Short | Forbidden synonyms |
|---|---|---|---|
| `--help` / `--version` | switch; `--version` at the root only | `-h` / `-V` | `--usage`; a valued `--version` anywhere |
| `--verbose` / `--debug` | count, more detail / switch, trace output | `-v` / none | `--debug` as a replacement for `--verbose` |
| `--quiet` / `--log-level` | switch / enum threshold | `-q` / none | `--silent`; `--loglevel`, `--log` |
| `--output` | path, the destination of the primary result, never a format | `-o` | `--out`, `--out-dir`, `--outdir` |
| `--force` / `--yes` / `--no-input` | override a refusal / answer a prompt / never prompt | none / `-y` / none | `--assume-yes`; `--non-interactive` |
| `--dry-run` / `--check` | switch, owners UX-ACT-13 / ARGS-CMD-15 | `-n` / none | `--what-if`, `--noop`, `--simulate`; `--verify-only` |
| `--offline` / `--locked` / `--frozen` | switches, FAM-VOC-09 | none | `--no-network`; `--immutable` |
| `--config` / `--project` | path: the tool's file / the project's | `-c` (bound-weak) / none | `--manifest-path` for the project file |
| `--directory` / `--global` | path, run as if started in DIR / switch | `-C` / `-g` | `--cwd`, `--chdir`, `--working-dir`; `--system` |
| `--jobs` | int, 0 means all logical cores | `-j` | `--threads`, `--concurrency`, `--parallel`, `--workers` |
| `--timeout` | `<DURATION>` | none | `--timeout-ms` |
| `--root` / `--work-dir` / `--repo` | the tree acted on / scratch space / `OWNER/REPO`, never a path | none | `--repo-root`, `--dir`, `--base-dir`; `--workdir`, `--tmp-dir` |
| `--self-test` / `--today` | switch / `YYYY-MM-DD` clock override | none | `--selftest`, `--test`; `--now`, `--date` |

Letter policy: `bound` is `-h -V -v -q -j -o -g -y -u -n -C`; `bound-weak` is `-c` (a new tool prefers leaving it unbound); `reserved` is `-f -i -l -W -?`, so a guess fails to parse. Any other letter takes a `local` row after the letter census; `-k` stays local only for a non-security meaning, because curl's `-k` is `--insecure`.

## Judgment tests

| Test | Question | How to answer | Passes | Fails |
|---|---|---|---|---|
| Whose-file test (FAM-VOC-07) | Does this flag point at the tool's file or the project's? | 1. Name the file. 2. Write `tool` if the tool reads it to configure itself on every run, `project` if it declares what one project wants. 3. Compare with the same name in every family tool. | `--config ~/.config/x/config.toml` (tool) beside `--project ./x.toml` (project). | `--config ./x.toml` for the project file while the sibling's `--config` is the tool file. |
| Lock-meaning test (FAM-VOC-09) | Does a `--frozen` run still reach the network or write the lock? | 1. Run it on a fresh lock with the network denied. 2. Run it on a stale lock. 3. A network attempt, a lock write or exit 0 on the stale lock: not Cargo's meaning, so rename or add an exemption row. | cargo 1.100.1 `build --frozen` exits 101 on a stale lock with no network call. | uv 0.13.9 `sync --frozen` exits 0 on a stale lock. |
| Same-concept test (FAM-VOC-13) | Does an existing name already carry this concept? | 1. Look the noun up in `vocabulary.toml`, the table above and the sibling tools' help. 2. Substitute: does the existing name lose information? 3. Compare types: same value grammar? Same concept on all three: reuse the name. | A new command that needs parallel workers takes `--jobs N`. | `--threads 8` beside an existing `--jobs`, or a `ref` key beside `identifier`. |
| Which-version test (FAM-VOC-18) | Which thing does this `version` version? | 1. List the subjects the object describes (tool, package, API, schema). 2. More than one: qualify each. 3. The document's shape version is `schema_version` (JDOC-EVO-01). | `{"name": "x", "version": "1.2.0"}` in a package record. | `{"version": "0.17.2", "packages": [...]}` where `version` is the tool's. |
| Letter census (FAM-VOC-25) | Do two of the six reference tools disagree with this meaning? | 1. Write the letter's meaning in git, curl, docker, kubectl, cargo and uv. 2. Count those that bind it to something else. 3. Two or more: `reserved` or `local` with a `why`. | `-u` for `--username`: curl and docker login agree, no reference tool disagrees. | `-l` for `--log-level`: docker run and kubectl bind `-l` to a label or selector. |

## Wrong and right

clap 4 derive, three letters and a synonym:

```rust
#[arg(short = 'v', long)] version: bool,            // wrong: -v is verbose only (FAM-VOC-05)
#[arg(short, long)] force: bool,                    // wrong: derives -f (FAM-VOC-06)
#[arg(short = 'j', long = "threads")] threads: usize, // wrong: forbidden synonym (FAM-VOC-03)
#[arg(short, long, action = ArgAction::Count)] verbose: u8, // right: -V comes from #[command(version)]
#[arg(long)] force: bool,                            // right
#[arg(short, long, value_name = "N")] jobs: usize,   // right: 0 means all logical cores
```

argparse, a working directory and a prompt:

```python
p.add_argument("--cwd")  # wrong: FAM-VOC-22
p.add_argument("-C", "--directory", metavar="DIR", type=Path)  # right
p.add_argument("--non-interactive", action="store_true")  # wrong: FAM-VOC-03
p.add_argument(
    "--no-input", action="store_true", help="never prompt; exit 2 naming the flag that answers"
)  # right
```

cobra, a dry run copied from kubectl:

```go
cmd.Flags().String("dry-run", "none", "none|client|server")    // wrong: valued --dry-run (FAM-VOC-26)
cmd.Flags().BoolP("dry-run", "n", false, "preview, write nothing")      // right
cmd.Flags().String("dry-run-mode", "client", "client|server")  // right, only in a Kubernetes mirror
```

One JSON document, wrong, then right (FAM-VOC-15, 16, 18):

```json
{"schema_version": 1, "version": "2.4.0", "kind": "registry", "pinned": "sha256:2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae"}
{"schema_version": 1, "tool_version": "2.4.0", "type": "registry", "manifest_digest": "sha256:2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae"}
```

## What agents get wrong here

Ranked by how often each class showed up in the measured family, the census and the held-out tools.

1. **Synonym invention.** The agent averages several ecosystems and coins a plausible word because it never opens the sibling tool: `--threads`, `--out`, `--workers`, `--cwd`, and the keys `ref`, `pinned`, `created` (FAM-VOC-03, 13, 22).
2. **Cross-tool copy.** The agent imports the meaning of the last tool it read: one tool's `--config` used as its sibling's, `--frozen` assumed offline, `--dry-run=client` copied from kubectl (FAM-VOC-02, 07, 09, 26).
3. **Short-letter guessing.** The agent types the letter its training data binds most often: `-v` for version, `-f` for force, `-i` for interactive, `-l` for label, `-n` for namespace (FAM-VOC-04b, 05, 06, 25). A reserved letter then fails to parse, and the usage class says "fix the call" (10). `-o json` is SEAM-22's.
4. **One name, two types.** A natural English word becomes a valued flag: a valued `--version` or `--description` on a subcommand, `--update BASELINE`, `--json FILE` (FAM-VOC-02), and one flag shown under four value names (12).
5. **Prompt hang.** The agent runs without a TTY and passes `--yes` where no answer is the safe default; the command waits on stdin until the harness kills it (FAM-VOC-23).
6. **Category-word overload.** `kind` for an artifact, a registry entry and a status in one document, a bare `version` read as the package version, a digest under `pinned` (FAM-VOC-16, 18, 15).
7. **Exit-number misreading.** 2 read as "findings" and 64 as "bad data", so a usage error is retried unchanged (FAM-VOC-10).
8. **Polarity guessing.** The agent learns `--must-only` from nine check scripts and passes it to a tenth that widens with `--strict` instead; the registry rows fix one meaning for each (FAM-VOC-02).
