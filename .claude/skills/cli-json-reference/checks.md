---
title: Deterministic gates
summary: The FAM-GATE rows and the six check scripts behind the argument and JSON rules, covering what each script decides and leaves undecided, the surface dump and its fidelity line, exemptions and the break ledger, baseline rotation, CI wiring, the pinned validators, and how to read a result
---

# Deterministic gates

Owns the machinery that turns the sibling rows into verdicts: the surface dump, the five linters and differs, `vocabulary.toml` as their input, `exemptions.toml`, `ledger.toml`, `contract.toml`, `cases.toml`, the committed baseline and the pinned external validators. Rows FAM-GATE-01 to 35. 09, 13 and 24 are retired and never reused; the numbers with no row here are listed under Variables. The content rules belong to the ARGS-VAL, ARGS-CMD, ARGS-EVO, JDOC-NAME, JDOC-SHAPE, JDOC-EVO, JSCH, SEAM and FAM-VOC rows. This file states which script decides which of them and never restates them. Shipped rows cited, never restated: UX-AGENT-03 (one document on every exit path), UX-CLI-11 (no prefix abbreviation), PY-CLI-05 (argparse keeps usage exit 2). Every row binds family tools, the ones listed in `vocabulary.toml`. A foreign tool's hits print as `info:` notes.

Contents: [Dates and versions](#dates-and-versions) · [Variables](#variables) · [The scripts](#the-scripts) · [Rule rows](#rule-rows) · [Fidelity](#fidelity) · [Exemptions and the ledger](#exemptions-and-the-ledger) · [Wiring into CI](#wiring-into-ci) · [Reading a result](#reading-a-result) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

Measured 2026-12-11 unless a row says otherwise.

| Fact | Source and date | Re-check |
|---|---|---|
| Six scripts, Python 3.11 or later, standard library only, plus one shared module, `_common.py`, that each script imports (it carries the strict readers, the report and the exemption and ledger gates). Self-test: `surface_dump.py` 21 cases over 5 rules, `surface_lint.py` 127 over 60, `surface_diff.py` 39 over 12, `json_sample_lint.py` 62 over 29, `schema_lint.py` 83 over 38, `schema_diff.py` 57 over 16, `_common.py` 7, all green | run | every change to `checks/`; the self-test is the re-check |
| `uvx check-jsonschema==0.40.0` exits 1 for an invalid instance, an unparseable instance and a missing schema alike. `-o JSON` separates `errors` (`path`, `message`) from `parse_errors`. It exits 0 on `{"n":1,"n":2}` and on `NaN`. Python `json.loads(bytes)` accepts 12 of 24 malformed probe cases, a BOM and UTF-16 among them; the shipped `strict_loads` rejects all 12 | measured | each validator release |
| Ajv 8.20.0 through ajv-cli 5.0.0 with ajv-formats 3.0.1: `--strict-schema=log` prints `strict mode: unknown keyword: "K"` on stderr and exits 0, an unknown `format` prints `error: unknown format` and exits 1, and the log line names no file. ajv-cli offers no draft-04 `--spec` | measured on Node 26.13 | each Ajv minor |
| External schema differs as a gate: getsentry `json-schema-diff` 0.1.8 caught 0 of 4 real output breaks of one measured CLI and raised about 44 false positives. npm `json-schema-diff` 1.0.0 failed on 56 of 56 roots (circular `$ref`) | measured | when either gains a direction mode |

**Pinned defaults.** These are house decisions. An adopter overrides each one once, in a decision file, and through a `[[pin]]` row where a script decides the row: owned tools dump from the parser model (01), more than 3 exemptions of one rule become one pin (06), the baseline is the last release tag (12), direction and reader are declared per document (14), and check scripts follow FAM-GATE-23.

## Variables

`CHECKS=.claude/skills/cli-json-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/cli-json-reference/checks` when installed globally). Run every script as `python3 -I "$CHECKS"/NAME.py`. When `python3` on `PATH` is a version-manager shim, use a real interpreter path: the probes and the help walk run with an empty `HOME`, which breaks a shim. `BIN` is the binary under test, an absolute path or a name on `PATH`: the help walk runs it from an empty directory. `GOLDEN` is the committed directory of current goldens: `contract.toml`, the schemas at the paths it lists, `surface.json` and `KNOWN-MISSES.md`. `baseline/` is the snapshot of `GOLDEN` at the last release tag plus a `RELEASE` file. `TAG` is a release tag `vX.Y.Z`, `SCHEMA` one schema file, `INSTANCE` one captured document, `SCRATCH` an empty scratch directory and `OWN` the directory of your own check scripts. Not in this file: FAM-GATE-03 (a clap `debug_assert()` test) did not pass the selection bar, so its number is retired from the shipped tables and not reused. FAM-GATE-15, 22, 26, 28, 29, 30, 32, 33 and 34 are decided inside the scripts and have no row here; a script may still print them. FAM-GATE-20 (invocation replay) and FAM-GATE-27 (completion merge) are not scripted yet. Each number keeps its meaning.

| File | Read by | Holds |
|---|---|---|
| `vocabulary.toml` | `--vocabulary` on every script | The family registry. Copy `"$CHECKS"/vocabulary.toml`, a template commented line by line. Declarations only, never a waiver |
| `exemptions.toml` | `--exemptions` on the three linters | Permanent deviations ([below](#exemptions-and-the-ledger)) |
| `ledger.toml` | `--ledger` on both diffs | Changes acknowledged since the baseline ([below](#exemptions-and-the-ledger)) |
| `contract.toml` | `--contract` on `schema_lint.py` and `schema_diff.py` | The schema manifest, block below |
| `cases.toml` | `json_sample_lint.py --cases` | The cases each JSON-emitting leaf needs, block below |
| `retirements.toml` | `surface_dump.py --retirements` | `[[retirement]]` rows (`old`, `new`, `status` `window` or `removed`, `since`, `removal`) copied into the dump |

```toml
# contract.toml (unknown keys exit 2). Optional per entry: reader, published, source_format, borrowed,
# dialect = "draft-07", description_percent, closed_by_bump, null_paths. ignore lists non-contract *.schema.json.
# Without published, JSCH-02 and 03 print did not run. source_format = "toml" skips the JSON-only rows (JDOC-SHAPE-08).
schema_version = 1
ignore = ["tests/**"]
[[schema]]
path = "schemas/install-report.schema.json"   # relative to contract.toml
document = "install_report"        # snake case, unique; the ledger's document name
tool = "mytool"
direction = "output"               # output | input | both
class = "output"                   # input-strict | input-fleet | lock | output | wire | public-wire | extensible | llm-portable
role = "report"                    # report | error | stream | findings | config | provenance | bundle | other
# reader = "strict"                # strict | tolerant; required on an input or both entry whose root is open

# cases.toml: one [[case]] per type (success and usage always; not_found with a required operand; empty without one); cwd and timeout are optional
schema_version = 1
tool = "mytool"
[[case]]
command = "package list"
type = "empty"
argv = ["package", "list", "--format", "json"]
cwd = "fixtures/empty-project"     # relative to cases.toml
```

## The scripts

| Script | Input | Decides | Does not decide |
|---|---|---|---|
| `surface_dump.py` | A binary walked through `--help` (`--extractor help`, layouts clap, argparse and cobra, and a lower-fidelity `generic` fallback), or one argparse `.py` file read with `ast` and never run (`--extractor argparse-ast`) | No rule. It writes one `surface.json` and checks it against `surface.schema.json` before writing. Its self-test proves the extractor side of FAM-GATE-25, 26, 28, 29, 30 | Hidden flags (no completion merge), constraint edges, switch defaults and value types on a help walk; the tool version; runtime captures; a command row with no description under a generic layout, and a command list printed as comma-separated words (npm); click and commander layouts |
| `surface_lint.py` | One or more dumps (all family dumps in one call), `vocabulary.toml`, `exemptions.toml` | ARGS-VAL-01 to 06, 08, 10, 12 to 14, 17 to 20, 23; ARGS-CMD-01 to 06, 09 to 13, 16, 20; ARGS-EVO-07, 13, 15; SEAM-01, 02, 16, 20 to 22, 24; FAM-VOC-01 to 03, 04b, 05 to 07, 09, 12, 22 to 26; JDOC-NAME-02; JDOC-SHAPE-05 and the message-only 04; FAM-GATE-01, 05, 06, 25, 31. ARGS-VAL-08 and 20 and ARGS-CMD-11 print as `info:` notes only; their numbers are retired from the shipped tables and not reused (`value-grammar.md`, `command-shape.md`). FAM-VOC-04b "no short row" and ARGS-CMD-02 print one finding per letter or name with the command count. | Argv probes, the product's source, help wording beyond its regexes, change over time, ARGS-VAL-14 on a plain string flag (an `unverified:` note), the judged halves of ARGS-CMD-01 and 04 |
| `surface_diff.py` | `--baseline` dump, current dump, `ledger.toml` | ARGS-EVO-01 to 05, 09, 10, 22 through codes G01 to G13, R01 to R03; FAM-GATE-16, 17 (D01), 21; the self-test covers 22. It refuses `--exemptions` (exit 2): only a ledger row acknowledges a break | Behaviour at an unchanged spelling (ARGS-EVO-17), a field one dump lacks (`did not run`), env value types, secrets from stdin, rotation, replay |
| `json_sample_lint.py` | `.json` and `.jsonl` samples, or `cases.toml` plus `-- BIN` (each case runs once) | JDOC-SHAPE-01, 06, 08, 12, 17, 18, 22 to 27, 29, 30; JDOC-NAME-12, 15, 17, 20 to 22, 25, 27, 31; JDOC-EVO-01, 29; FAM-VOC-03, 15, 16; FAM-GATE-05, 08 | Key and enum case (FAM-GATE-10), required against optional, enum membership, the meaning of `null`, cross-field rules, rerun determinism, machine-local paths (20), bytes on a pty, a killed stream |
| `schema_lint.py` | `contract.toml` and its schemas, no validator | JSCH-01, 02, 08 to 12, 14, 18, 22 to 24; JDOC-NAME-01, 06, 08, 10, 13 to 16, 18, 23; JDOC-SHAPE-02, 03, 08, 09, 15, 16, 25, 29; JDOC-EVO-02, 08, 28; SEAM-03, 04; FAM-VOC-03, 20; FAM-GATE-05, 14 | Instance validity (JSCH-07, 17, FAM-GATE-19), the Ajv compile half of JSCH-12, remote `$ref`, generated-golden equality (JSCH-06), `public-wire` closure |
| `schema_diff.py` | `contract.toml`, `--baseline` directory, `ledger.toml` | JDOC-EVO-05, 07 to 09, 16, 29; JDOC-SHAPE-11, 26, 31; JSCH-03; FAM-GATE-02, 14, 16, 17, 21 through codes B01 to B12, IN-01 to IN-07, U01 to U07, C01, D01; the self-test covers 22, 32 to 34. It refuses `--exemptions` (exit 2): only a ledger row acknowledges a break | A meaning change at an unchanged type (JDOC-EVO-06), whether a reader fills a `default`, cross-field rules, cross-file `$ref` (U05), one key spelling across config, output and input |

## Rule rows

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| FAM-GATE-01 | Export every owned CLI's surface as `surface.json` v1 from its parser model (a walk over the parser's command tree in the tool's own test, or `surface_dump.py --extractor argparse-ast`), and give a help-walk dump only to a binary you do not own. | A help walk on one measured clap CLI lost 13 of 13 hidden flags, 168 of 176 defaults and every `conflicts` and `requires` edge, so the rows that read them never run. | `surface_lint.py --vocabulary vocabulary.toml`: no FAM-GATE-01 line (a tool with `owned = true` and `extractor.kind` `help`). | SHOULD, pinned |
| FAM-GATE-02 | Make every check print the fidelity line first and `ran:` and `did not run:` as its last two lines, report a rule whose input is missing as `did not run: RULE (input)` and never as a pass, and keep every UNDECIDABLE schema change (U01 to U07) red until a ledger row acknowledges it. | "Did not look" must not read as "clean". Env names were 0 of 9 under `-h` and 9 of 9 under `--help` on one measured CLI, and incomplete help coverage caused every false positive of a 9,930-command agent verifier (arXiv 2609.11957). | Each script's `--self-test` exits 0 (its `plain-tail` case checks both ends). For your own check, line 1 of a plain report matches `^fidelity: .* \| walked .* \| recovers=.* \| lost=.* \| suspect .* \| crosscheck=` and the last two start `ran: ` and `did not run: `. | MUST |
| FAM-GATE-04 | Run `surface_lint.py` in CI over all family dumps in one call, with `vocabulary.toml` and `exemptions.toml`, and fail the job on its exit 1. | The surface rows are prose until one runner gates them, and the cross-tool rows (FAM-VOC-02, 07, 12) compare only the dumps of one call. | The CI block below; exit 0. | SHOULD |
| FAM-GATE-05 | Silence a lint finding only with an `[[exemption]]` that matches its rule, tool and pointer exactly, cites an existing decision file and a non-empty reason, and is deleted once it matches nothing. Never pass `--exemptions` to a diff script. | A deviation passes with a recorded reason instead of a weakened rule, and a stale row hides the next real hit at that place. `surface_diff.py` applies exemptions too, and a row there silences a break the ledger must carry. | A stale row is a FAM-GATE-05 MUST finding. A rule that is never exemptible, a missing decision file, an empty reason or a past `expires_on` exits 2. | MUST, pinned |
| FAM-GATE-06 | Record a tool-wide deviation as one `[[pin]]` with a `scope`, never as one `[[exemption]]` per command. | One measured CLI carried 8 of its 12 exemptions for one rule, and per-command rows grow with every new command. | `surface_lint.py --exemptions exemptions.toml`: no FAM-GATE-06 line (more than 3 exemptions for one rule and tool with no pin). | SHOULD, pinned |
| FAM-GATE-07 | Parse every JSON input that a gate did not write itself with the vendored `strict_loads` (copy it and `StrictJSONError` from `_common.py`), and never read a schema validator's exit 0 as a strictness verdict. | `json.loads(bytes)` accepted 12 of 24 malformed cases and `raw_decode` keeps the last duplicate key. check-jsonschema 0.40.0 exits 0 on a duplicate key and on `NaN`. | Run `json_sample_lint.py` before the validator. Block FAM-GATE-07 and 10 locates parses; a hit on a verdict path in a module without `strict_loads` is the finding. | MUST |
| FAM-GATE-08 | Gate every JSON-emitting leaf on the cases its operands allow in `cases.toml`: `success` and `usage` always, `not_found` for a leaf with a required operand, `empty` for a leaf with none (JDOC-SHAPE-12), and run them with `--surface`, so a leaf without its cases and a case naming a removed command both fail. On a dump without `output_mode` the missing-case half prints one `info:` line and `did not run: FAM-GATE-08 (field output_mode lost)`. | A success-only gate misses the parser-error path: one measured CLI printed 0 bytes under `--format json` on a usage error, and 7 of 14 measured check scripts printed empty stdout on one. | `json_sample_lint.py --cases cases.toml --surface "$GOLDEN"/surface.json -- "$BIN"`: no FAM-GATE-08 line. | SHOULD |
| FAM-GATE-10 | Decide key case and enum case on schema `properties`, `enum` and `const` only, list map-valued objects in `[json].map_paths`, and never fail a build on a key-case regex run over samples. | 100% of schema-less key-case hits on one measured CLI were map keys (`darwin/amd64`, `os.features`), and an agent then deletes the rule. | `schema_lint.py` JDOC-NAME-01 lines are the only case findings (`json_sample_lint.py` has no case rule). Block FAM-GATE-07 and 10 locates any other case check. | MUST |
| FAM-GATE-11 | Pin the instance validator and read its JSON report (`uvx check-jsonschema==0.40.0 ... -o JSON`), never pass `--fill-defaults`, and count an invalid fixture only when `parse_errors` is empty and its recorded `path` and message match. Compile with Ajv only through the pinned command in block FAM-GATE-11. | The validator exits 1 for an invalid, an unparseable and a missing input alike, so a corrupt fixture passes a failure-only test. An unpinned version moves `format` verdicts. | Block FAM-GATE-11: every validator call carries a pin and `-o JSON`; no `--fill-defaults`. | SHOULD |
| FAM-GATE-12 | Diff the surface and every schema against a committed `baseline/` that is the snapshot of `GOLDEN` at the release tag named in `baseline/RELEASE`, rotate it only with the rotation step in its own commit, and touch `baseline/` in no other commit. | A diff against main compares a break with itself, and an agent that regenerates golden and baseline together makes the gate approve its own break. | Block FAM-GATE-12 prints nothing. | MUST, pinned |
| FAM-GATE-14 | List every schema in `contract.toml` with its `direction`, give every `input` or `both` entry whose root is open a `reader`, and ledger any change of `direction` or `reader`. | One edit is additive for an output and breaking for an input. 8 of 9 input cells of one measured config schema stayed UNDECIDABLE until `reader` was declared, and `tolerant` is the easy self-approval. | `schema_lint.py`: no FAM-GATE-14 line (an unlisted `*.schema.json` under the manifest's directory, or a missing `reader`). `schema_diff.py`: no C01 line. | MUST, pinned |
| FAM-GATE-16 | Acknowledge every BREAKING, WARN, UNDECIDABLE and DOC change of a diff with one `[[break]]` row whose reason names what a caller must change, and delete a row once it matches no change. | Silence on WARN is the class an agent ignores, and `reason = "update"` across 148 findings, 42% of them doc-only, hides which invocation broke. The ledger is the release's breaking-change list. | Both diffs with `--ledger`: no FAM-GATE-16 line and no unacknowledged code line. An unknown key or an empty reason exits 2. | MUST |
| FAM-GATE-17 | Acknowledge a changed help or description text (D01) with `rule = "doc"` when no caller would act differently, and with `semantic` when one would (the ARGS-EVO-18 reading). | Defaults, units and ranges live in help text. 46 of 78 ledger rows of one measured CLI were `doc`. | Both diffs: no D01 line without a row. | SHOULD |
| FAM-GATE-18 | Never gate an output document on an external schema differ (getsentry or npm `json-schema-diff`, PyPI `jsonschema-diff`); gate it on `schema_diff.py`. | They decide one validator direction: 0 of 4 real output breaks caught, about 44 false positives, and a stack overflow on a recursive root. | `git grep -n -e 'json-schema-diff' -e 'jsonschema-diff' -- ':(exclude,glob)**/cli-json-reference/**'` prints nothing, or a pinned call on an `input` document. | SHOULD |
| FAM-GATE-19 | At each release, commit one captured `--format json` instance per report root, with volatile values redacted by JSON path and never regenerated, and lint and validate every instance on every run. | Schema and emitter drift apart where no differ looks. One measured CLI held captured instances for 25 of its 56 report roots. | `json_sample_lint.py` over the instances exits 0, and the validator call in block FAM-GATE-11 passes. | SHOULD |
| FAM-GATE-21 | Keep `KNOWN-MISSES.md` in `GOLDEN`, listing what the differs do not model, so it lands beside the baseline dump and in the baseline directory. | "The differ passed" is read as "nothing broke", while behaviour at an unchanged spelling, cross-field rules and env meaning stay invisible to it. | Both diffs: no FAM-GATE-21 line. Every red run prints `info: FAM-GATE-21 known misses: PATH`. | SHOULD |
| FAM-GATE-23 | Write every check script of the family as one Python 3.11 standard-library file run with `python3 -I`, exiting 0 clean, 1 findings and 2 usage or broken input, failing by default, with `--self-test` over planted fixtures, `--must-only`, `--format` choices `plain` and `json` (the JDOC-SHAPE-23 findings document), and `allow_abbrev=False` on every parser. | Measured over 58 check scripts: 0 set `allow_abbrev=False`, 14 used `--format text`, 10 printed bare arrays and 0 of 14 JSON emitters carried `schema_version`. A checker family must pass its own gates. | Block FAM-GATE-23 prints nothing. | MUST, pinned |
| FAM-GATE-25 | Give every field of every arg and command object in an exported dump a `provenance` entry naming its route, and never emit a field listed in `lost_fields`. | Without provenance an absent `repeatable` cannot tell false from unseen: help marked 0 of 32 repeatable flags of one measured CLI. | `surface_lint.py`: no FAM-GATE-25 line. | SHOULD |
| FAM-GATE-31 | Set a help-walk `value_type` only through the registry (`surface_dump.py --vocabulary`), and treat a value name as a type only after the name-to-type reading: would two tools that print this value name accept the same values? | Help shows display names, not types, and a guessed type turns ARGS-VAL-14 into false findings. | `surface_lint.py`: no FAM-GATE-31 line. The reviewer applies the reading and files it as `unverified: reading heuristic FAM-GATE-31` under Needs human review; no script prints it. | SHOULD |
| FAM-GATE-35 | Where `contract.toml` says `reader = "strict"`, close the schema node too, and apply the reader-closure reading to every open input schema: does the reader's code or doc call an unknown key an error, and does the declared `reader` agree? | A declaration that disagrees with the reader is a silent wrong verdict. One measured config schema left its root open while its docs called unknown keys an error. | Reading heuristic. The reviewer applies the reading and files it as `unverified: reading heuristic FAM-GATE-35` under Needs human review; no script prints it. | SHOULD |

```sh
# FAM-GATE-07 and 10: locators; a parse on a verdict path without strict_loads, or a key-case check over samples, is the finding
git ls-files -z -- ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.sh' ':(exclude,glob)**/cli-json-reference/**' \
  | xargs -0 -r grep -H -n -E -e 'json\.loads?\(' -e 'raw_decode\(' -e '[Ss]nake.?[Cc]ase' -e '[Cc]amel.?[Cc]ase' --
# FAM-GATE-11: every validator hit carries a version pin and -o JSON; any --fill-defaults is a finding
git ls-files -z -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' ':(glob)**/*.toml' | xargs -0 -r grep -H -n -e 'check-jsonschema' -e 'fill-defaults' -e 'ajv' --
uvx check-jsonschema==0.40.0 --schemafile "$SCHEMA" -o JSON "$INSTANCE"
# JSCH-12 compile, one schema per call (--spec=draft7 for draft-07): any printed line is a finding
npx --yes -p ajv@8.20.0 -p ajv-cli@5.0.0 -p ajv-formats@3.0.1 -- ajv compile --spec=draft2020 --strict-schema=log \
  --strict-types=false --strict-required=false --strict-tuples=false -c ajv-formats -s "$SCHEMA" 2>&1 \
  | grep -e 'unknown keyword' -e 'error:' | grep -v -F -e 'keyword: "x-'
# FAM-GATE-12: any printed line is a finding; the block exits 0, so fail a CI step on output
if ! test -s baseline/RELEASE; then git tag -l 'v[0-9]*'; else
  read -r REL < baseline/RELEASE
  printf '%s\n' "$REL" | grep -v -x -E -e 'v[0-9]+\.[0-9]+\.[0-9]+' || true
  git merge-base --is-ancestor "$REL" HEAD || echo "baseline $REL is not an ancestor of HEAD"
  git tag -l 'v*' --contains "$REL" | grep -x -E -e 'v[0-9]+\.[0-9]+\.[0-9]+' | grep -v -x -F -e "$REL" || true
  git log --format='%h %s' origin/main..HEAD -- baseline | grep -v -F -e 'chore(contract): rotate the baseline to' || true
fi
# FAM-GATE-23: any printed line is a finding
for s in "$OWN"/*.py; do
  rc=0; python3 -I "$s" --self-tes </dev/null >/dev/null 2>&1 || rc=$?
  test "$rc" -eq 2 || echo "$s: abbreviation accepted"
  python3 -I "$s" --self-test </dev/null >/dev/null 2>&1 || echo "$s: self-test red"
done
```

## Fidelity

A dump is only as good as its route. Every field a route cannot read goes into `lost_fields`, and every rule that needs it prints `did not run`.

| Route | Recovers | Loses | Measured |
|---|---|---|---|
| Parser-model export, written by an owned tool's own test | Every field of `surface.json` | Nothing the parser holds | One clap exporter: 88 nodes, 504 args, 10 `overrides` members left empty by an exporter bug |
| `--extractor argparse-ast` | 19 fields, `value_type`, `arity`, `required`, `conflicts` and `hidden` among them | `delimiter`, `env`, `config_key`, `global`, `stability`, `requirements`, `overrides`, `equals_required`, `hyphen_values_allowed`, `output_mode`, `exit_codes`. A computed name, a loop or `parents=` is a dropped row | 419 `add_argument` calls, 0 with a computed name |
| `--extractor help` with `--help` | `long`, `short`, `aliases`, `value_name`, `value_optional`, `equals_required`, `repeatable`, `position`, `default_values`, `choices`, `env`, `negates`, `summary`, `help` | `value_type` (unless the registry maps it) and 15 more, switch defaults always | One clap CLI: 345 of 345 visible long flags, 0 of 13 hidden flags, 8 of 176 defaults, 0 constraint edges, 9 of 9 env names from help prose, and 0 of 9 under `-h`: never pass `--help-flag -h` |
| A fish completion script, read by hand | Hidden flags and commands | Option lines at depth 3 or deeper; it lists aliases as commands | 13 of 13 hidden flags, 4 of 4 hidden commands, 4 of 81 nodes with no option lines, 4 alias nodes |

The help walk runs `BIN path... --help` once per node, breadth first, from an empty working directory with an empty `HOME`, stdin from `/dev/null`, `NO_COLOR=1`, `TERM=dumb`, `PAGER=cat` and `COLUMNS=200`. A node counts as parsed when its help yields a heading or a flag row, never by exit code (git prints help with exit 129). It accepts an option row only when the spec column holds a flag token within 2 columns of the section indent: without that bound, 384 of 953 rows of one measured CLI were junk. It exits 1 with the dump written when it hits `--max-nodes` (default 400) or drops more than 10% of candidate rows. Treat that exit as red. swift-argument-parser, System.CommandLine and in-process cobra extraction are unmeasured as of 2026-12-11, so those tools get the help walk. Every dump-reading run prints one fidelity line per dump, first. Set `owned = true` for a tool your repository builds even before it has an exporter: the help walk then draws one FAM-GATE-01 SHOULD finding, which is the honest record; `owned = false` is only for a tool you do not build. A sample or schema run prints `extractor=files(LABEL,-)`. `version=-` means the dump has no `tool_version`. A help walk and the AST route never read one: pass `--tool-version X.Y.Z` to `surface_dump.py`, or ARGS-EVO-09 and 10 print `did not run`. When no clap, argparse or cobra profile matches, the walk falls back to the `generic` layout and the fidelity line says `generic`: a line whose first token is a flag is an option row under any heading, a heading is a line ending in `:` or an all-caps line, and a command row is an indented word and a description under a heading that names commands (`gh` and `git -h` parse this way). Fidelity is lower there, so read `rows_dropped` before you trust the dump. The walk runs with an empty `HOME`, so a shim that needs one (a rustup `cargo`, an asdf or mise shim) prints an error instead of help: name the real binary. `seconds` is printed by `surface_dump.py` on stderr and is `-` on every other script, because the dump holds no timing.

```text
fidelity: extractor=help(clap,--help) version=- | walked nodes=3 invocations=3 seconds=0.092 capped=false | recovers=long,short,...,help | lost=value_type,required,...,exit_codes | suspect rows_dropped=0 classes= prose_defaults=0 heuristic_choices=0 | crosscheck=none:nodes=0,only_there=0,only_here=0
```

## Exemptions and the ledger

Two files, two cadences. `exemptions.toml` pins a permanent deviation from a lint rule. `ledger.toml` acknowledges a change since the baseline, and the rotation empties it. `vocabulary.toml` never holds either. A document whose format a third-party spec defines (SARIF, CycloneDX, OCI) is exempt as a whole through one `[json].mirrors` line or a `borrowed` contract key, never key by key.

```toml
# exemptions.toml
schema_version = 1
[[exemption]]
rule = "FAM-VOC-06"
tool = "mytool"
pointer = "package delete --force"   # the finding's location as printed, with or without the leading tool name: "<command path>[ <flag>]", or "FILE#/pointer", or the bare RFC 6901 pointer
reason = "-f stays until 2.0; removal is in the 2.0 plan"
decision = "docs/decisions/force-short.md"   # must exist, relative to this file
# ledger.toml
schema_version = 1
[[break]]
document = "surface:mytool"          # surface_diff: surface:<tool>; schema_diff: the contract document name
subjects = ["package push"]          # commands or document roots the change reaches, or ["*"]
rule = "G04"                         # the change code, "doc" for D01, or "semantic"
pointer = "/root/commands/0/commands/0/args/0"   # into the baseline for a removal or change, the current file for an addition
reason = "the package operand is now required; announced in the 1.9 release notes"
# rule = "doc" with pointer = "*" acknowledges every D01 of the document;
# "*" with any other rule exits 2
```

- **Match.** An exemption matches rule, tool and pointer exactly; an optional `expires_on` date in the past exits 2. A `[[pin]]` row (`rule`, `tool`, `scope` of `all` or a command path prefix, `decision`) matches every finding of its rule and tool under its scope. A match prints `exempt: RULE POINTER -> DECISION`. A ledger row matches on document and pointer, a `rule` equal to the code (or `doc` for D01, or `semantic`), and `subjects` that contain the change's subjects. It prints `acknowledged:`.
- **Stale.** An exemption whose rule ran for a tool in the run and matched nothing is a FAM-GATE-05 MUST finding. A ledger row that matched no change for a document in the run is a FAM-GATE-16 MUST finding, except `semantic`, which records a meaning change the differ cannot see and counts toward the document's bump. A rule that did not run never makes a row stale, so a partial run stays green. Delete a stale row only after you know why it stopped matching.
- **Never exemptible.** Any rule outside the ARGS, JDOC, JSCH, SEAM, FAM-VOC and FAM-GATE prefixes: a UX-CLI, UX-ACT, UX-TEXT, UX-AGENT or language-set finding goes to that skill's owner. Within the prefixes, ARGS-VAL-14, ARGS-EVO-05, JDOC-NAME-17, JDOC-NAME-20, JDOC-NAME-27, FAM-GATE-05 and FAM-GATE-16. ARGS-EVO-05 never goes through the ledger either.

## Wiring into CI

Commit the current dump and schemas under `GOLDEN`. CI regenerates them (the schemas with your tool's own command into `GOLDEN`, the dump into `SCRATCH`, through its own exporter for an owned tool) and fails on any difference, then lints and diffs. The dump holds no timing, so two dumps of one binary are byte-identical and the comparison is a plain `diff`. `set -e` stops at the first red. Run the FAM-GATE-12 block as its own step: `sh fam-gate-12.sh | tee out; test ! -s out`. Before the first release tag there is no baseline, and every surface and schema counts as new.

```sh
set -eu
CHECKS=.claude/skills/cli-json-reference/checks GOLDEN=contract BIN=mytool SCRATCH=ci-scratch && mkdir -p "$SCRATCH"
for s in surface_dump surface_lint surface_diff json_sample_lint schema_lint schema_diff; do python3 -I "$CHECKS/$s.py" --self-test; done
python3 -I "$CHECKS"/surface_dump.py --extractor help --vocabulary vocabulary.toml -o "$SCRATCH"/surface.json -- "$BIN"   # owned = false only; an owned tool writes "$SCRATCH"/surface.json with its own parser-model exporter here (FAM-GATE-01)
diff "$GOLDEN"/surface.json "$SCRATCH"/surface.json
"$BIN" schema export --output "$GOLDEN"/schemas   # your tool's own schema command; this line is what the next one checks
git diff --exit-code -- "$GOLDEN"
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml --exemptions exemptions.toml "$GOLDEN"/surface.json
python3 -I "$CHECKS"/json_sample_lint.py --cases cases.toml --surface "$GOLDEN"/surface.json --vocabulary vocabulary.toml --exemptions exemptions.toml -- "$BIN"
python3 -I "$CHECKS"/schema_lint.py --contract "$GOLDEN"/contract.toml --vocabulary vocabulary.toml --exemptions exemptions.toml
if test -s baseline/RELEASE; then
  python3 -I "$CHECKS"/surface_diff.py --baseline baseline/surface.json --ledger ledger.toml --vocabulary vocabulary.toml "$GOLDEN"/surface.json
  python3 -I "$CHECKS"/schema_diff.py --contract "$GOLDEN"/contract.toml --baseline baseline --ledger ledger.toml
fi
```

**Rotation**, after `TAG` is pushed, in a commit that contains nothing else:

```sh
set -eu; TAG=v1.4.0 GOLDEN=contract
git merge-base --is-ancestor "$TAG" HEAD
git rm -r -q --ignore-unmatch baseline && mkdir -p baseline
git archive --format=tar "$TAG:$GOLDEN" | tar -x -f - -C baseline
printf '%s\n' "$TAG" > baseline/RELEASE && printf 'schema_version = 1\n' > ledger.toml
git add baseline ledger.toml && git commit -m "chore(contract): rotate the baseline to $TAG"
```

**Red demo.** Run it once when wiring the gate, and again after any change to the CI step. It renames the first long flag in a copy of the current dump, and the diff must exit 1 with a G02 line. An exit 0 means the gate cannot fail.

```sh
awk '!d && /"long": *"--/ { sub(/"long": *"--/, "\"long\": \"--zz-"); d = 1 } { print }' "$GOLDEN"/surface.json > "$SCRATCH"/planted.json
rc=0; python3 -I "$CHECKS"/surface_diff.py --baseline "$GOLDEN"/surface.json "$SCRATCH"/planted.json > "$SCRATCH"/demo.txt || rc=$?
test "$rc" -eq 1 && grep -q -F ' G02 BREAKING' "$SCRATCH"/demo.txt || echo "red demo: the gate cannot fail"
```

## Reading a result

- **Exit codes.** 0 clean, 1 findings (stale rows included), 2 usage error, broken input, no rule able to run, or a crash. A crash never exits 1. `--must-only` still prints SHOULD findings and exits 1 only on a MUST.
- **ran and did not run.** A green run proves only the rules on its `ran:` line. Leave out the flag of a file the project does not have: its rows then print under `did not run:` with the file name. Passing a missing path exits 2. A file holding only `schema_version = 1` is valid. The input word says what was missing: `registry`, `exemptions`, `ledger`, `contract`, `baseline`, `cases`, `surface`, `exit code`, `network`, `schema`, or `field NAME lost`, `not looked at` or `not comparable`, `reading heuristic`, and a reason with two halves (`field config_key lost; the [env:] half ran`). A rule in `did not run` is unchecked, never passed. Supply the input, or run the row's own probe from the depth file that owns it. On a help-walk dump the MUST rows ARGS-VAL-12 and 14 always land there. Outside every script: argv and env probes, source screens, reading heuristics, instance validity, rerun determinism, pty bytes, replay of documented invocations, and behaviour at an unchanged spelling. A green gate says nothing about them.
- **UNDECIDABLE.** U01 is a keyword outside the differ's allowlist, U02 a changed `pattern`, U03 a changed `format`, U04 `additionalProperties` switched between boolean and schema, U05 an arm that cannot be paired, an overlapping `oneOf` arm on input or a cross-file `$ref`, U06 `unevaluatedProperties` beside `allOf` or `$ref`, and U07 a changed `$schema`. Each stays red until a ledger row says which callers you checked. WARN (G10, a gained `requires` or `conflicts` edge, and a command hidden inside its window) gates exactly like BREAKING.
- **verdicts.** One line per document and direction: `safe`, `breaking`, `undecidable` and `share`, the UNDECIDABLE fraction of the non-DOC changes. A `both` document takes the worse column. The surface diff always prints `direction=input` and `undecidable=0`, because an unreadable field goes to `did not run`. `info:` never gates. `info: DOCUMENT is new since the baseline` marks a schema the baseline does not list; it is additive. `unverified:` names a candidate for a reading heuristic and never counts as a pass. `absent:` marks a surface a tool lacks; today only SEAM-21 prints it, as a note, never a finding.

## What agents get wrong here

1. **Reading "did not run" as clean.** The agent dumps with a help walk, sees exit 0, and never reads the `did not run:` line holding every MUST that needs a type, an arity or a constraint edge. It picks `-h` for speed and loses every env name (FAM-GATE-01, 02).
2. **Self-approval.** The agent regenerates golden and baseline together, writes `reason = "update"` on every ledger row, declares `reader = "tolerant"` because it clears the cell, or deletes a stale row without asking why it went stale (FAM-GATE-12, 14, 16).
3. **The wrong waiver file.** The agent puts a break into `exemptions.toml` and passes it to `surface_diff.py`, exempts a UX row, or adds a waiver to `vocabulary.toml` (FAM-GATE-05).
4. **A lenient tool as the strictness gate.** The agent parses with `json.loads`, reads check-jsonschema's exit 1 as "invalid" on an unparseable fixture, or trusts an external differ's breaking verdict (FAM-GATE-07, 11, 18).
5. **Success path only.** The agent gates the one case that works, so the usage-error path prints nothing under `--format json` and a new command ships without cases (FAM-GATE-08).
6. **Gates that cannot fail, or fail on noise.** The agent wires a step, sees green and never runs the red demo. Or it runs a snake-case regex over sample keys, drowns in map keys and drops the rule (FAM-GATE-10).
