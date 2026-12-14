---
title: Argument surface evolution and deprecation
summary: ARGS-EVO rows for what breaks a command line (commands, flags, operands, env vars, defaults, exit codes), how to classify a change, and how to rename or retire a spelling through a warning window and a tombstone without breaking scripts and agents
---

# Argument surface evolution and deprecation

Owns change over time on a command-line surface: what counts as breaking, how a rename runs through a deprecation window, what a retired spelling prints, and when a window closes. Rows ARGS-EVO-01 to 18, 20, 22 and 23. ARGS-EVO-19 is retired and its number is not reused; ARGS-EVO-21 (the audience-tier table) is folded into ARGS-EVO-11's admin-facing threshold. The surface's shape at one point in time belongs to this skill's siblings: value grammar is `value-grammar.md` (ARGS-VAL), command and alias shape is `command-shape.md` (ARGS-CMD; the alias allowlist is `[aliases]` in `vocabulary.toml`), env var naming is `flag-env-config.md` (SEAM), the usage exit class is `family-vocabulary.md` (FAM-VOC-10), JSON field evolution and `schema_diff.py` are `versioning.md` (JDOC-EVO), the `usage_error` document is `document-shape.md` (JDOC-SHAPE-30), and dump extraction, baseline rotation and the ledger join are `checks.md` (FAM-GATE). Shipped rows cited, never restated: UX-CLI-11 (no prefix matching), UX-CLI-07 and UX-CLI-12 (they send their renames here for a window), UX-TEXT-05 (diagnostic shape), UX-AGENT-03 (one JSON document on every exit) and UX-AGENT-24 (MCP tool-name renames).

Contents: [Dates and versions](#dates-and-versions) · [Variables and scope](#variables-and-scope) · [Surface diff](#surface-diff-against-the-last-release) · [Classification table](#classification-table) · [Warning and tombstone probes](#warning-tombstone-and-switch-probes) · [Registry and help listing](#registry-help-listing-and-experimental-marks) · [Windows and sweeps](#windows-and-repository-sweeps) · [Read, never computed](#read-never-computed) · [Judgment tests](#judgment-tests) · [Examples](#examples) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

| Fact | Source and date | Re-check |
|---|---|---|
| argparse 3.13 `deprecated=True` prints `warning: option '--legs' is deprecated` on stderr (no replacement, no version) and keeps the flag listed in help | Python 3.13 argparse docs plus a run, 2026-12-11 | each Python minor |
| Click 8.5.1 `deprecated=True` prints `DeprecationWarning: The option 'old' is deprecated.` and appends `(DEPRECATED)` in help; one run with two deprecated options printed only one option line (cause not investigated) | click `core.py` plus a run, 2026-12-11 | each Click minor |
| pflag `MarkDeprecated` prints `Flag --x has been deprecated, <msg>` and hides the flag; `MarkShorthandDeprecated` hides only the letter; whether cobra flushes the line to stderr inside a command is unverified | pflag `flag.go`, cobra `command.go` source, 2026-12-11 | each cobra minor |
| clap 4.6.10 has no deprecation attribute; an `alias` is a hidden flag that prints nothing | docs.rs clap `Arg`, 2026-12-11 | each clap minor |
| oclif `warn()` is a no-op under `jsonEnabled()`; Salesforce CLI moves the warning into a JSON property and requires a 4-month minimum window | oclif/core `command.ts`; Salesforce CLI deprecation policy; fetched 2026-12-11 | 12 months |
| Kubernetes deprecation policy: rule 5a (user-facing CLI: 2 releases and 12 months), 5b (admin-facing: 1 release and 6 months), 5c (never deprecate toward a less stable element), 6 (warn, optionally disable); alpha surface takes no window. semver 2.0.0 item 4 (anything may change in 0.y.z) and item 7 (marking deprecated is a minor change) | kubernetes.io deprecation policy, fetched 2026-12-11; semver.org 2.0.0, stable | 12 months |
| Measured windows: ruff CLI removals after 119 and 147 days; Docker CLI-flag removals at least 175 days, median 506 (n=16); uv 0.13.9 `--isolated` warning for 864 days and `--index-url` for 785 days with no removal release; cargo 1.100.1 `--all` marked "(deprecated)" in help with no runtime warning | changelogs, release lists and runs, 2026-12-11 | 6 months for the open windows, 12 months otherwise |
| Foreign retirements: git 2.43.0 `branch --set-upstream` names the replacement but has no version, no `error:` prefix and exits 128; ruff 0.17.5 answers removed `--show-source` with a typo hint for `--show-files`; npm 11.20.0 `ls --production` warns with no removal release and no switch; cargo's `-Z unstable-options` CLI gate fails loudly | runs, 2026-12-11 | 12 months |
| AWS CLI v2 shipped 7 default changes in one major, each with an opt-back switch, and shipped `ecr get-login-password` in v1.17.10 before `get-login` left in v2 | AWS CLI v2 migration guide, fetched 2026-12-11 | historic, no re-check |

No primary source gives a 0.x window: semver item 4 allows anything, and the Kubernetes and PEP 387 policies are post-1.0. **Pinned defaults**, each overridable once by an adopter in its stability document: the warning line `warning: <old> is deprecated and will be removed in <X.Y.Z>; use <new>`; the tombstone lines `error: <old> was removed in <X.Y.Z>` and `help: use <new>`; the switch `<TOOL>_DEPRECATIONS=allow|warn|deny` with default `warn`; windows of 2 minors and 120 days on 0.x, 2 releases and 12 months from 1.0, 1 release and 6 months for admin-facing components; all of 0.x as one major line; window closure at 12 months; the help prefixes `(Deprecated: use <new>)` and `(experimental)`; the file names `retirements.toml`, `ledger.toml` and `stability.md` (any case).

## Variables and scope

`CHECKS=.claude/skills/cli-json-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/cli-json-reference/checks` when installed globally). `BIN` is the binary under test at a version you name; an installed release and a dev build differ. `TOOL` is its `[[tool]] name` in `vocabulary.toml`, and `VERSION` the X.Y.Z of the binary you ran. `SCRIPT` is a Python argparse file. `LAST_TAG` is the last release tag. "The usage code" is the runtime's usage code (FAM-VOC-10: 64, or 2 under argparse per PY-CLI-05); "78" is EX_CONFIG. `retirements.toml` is the deprecation registry (ARGS-EVO-07). Its `old` and `new` are the spelling after the tool name: a command path (`package upload`), a command path and a flag (`config registry add --url`), or a root flag alone (`--url`). `ledger.toml` acknowledges changes, `baseline/surface.json` is the dump taken at `LAST_TAG`, never at `main`.

Scope: the rows bind tools listed in `vocabulary.toml` `[[tool]]`. A tool not listed is foreign and its hits print as `info:` notes. A tool that mirrors a third-party CLI argument for argument is exempt as a whole: leave it out of `[[tool]]`, so its hits print as `info:`, and name the mirrored CLI in the stability document. Precondition: prefix matching is off (UX-CLI-11; `allow_abbrev=False` under argparse). Without it a new optional flag can make an existing abbreviation ambiguous, so no change below is additive; 0 of 58 measured argparse check scripts set it.

## Surface diff against the last release

An owned tool exports `surface.json` from its parser model (extractor kind `clap`, `cobra` or `argparse_ast`). A help walk loses `required`, `hidden`, `deprecated`, `stability`, `global` and every switch default, and each code that needs a lost field prints `did not run`, never a pass. To audit a tool you do not own, dump the old and the new binary and diff the two dumps.

```sh
# one dump per tool: help for a binary, argparse-ast for a script
python3 -I "$CHECKS"/surface_dump.py --extractor help --tool "$TOOL" --tool-version "$VERSION" --vocabulary vocabulary.toml --retirements retirements.toml -o a.json -- "$BIN"
python3 -I "$CHECKS"/surface_dump.py --extractor argparse-ast --tool "$TOOL" --retirements retirements.toml -o b.json "$SCRIPT"
python3 -I "$CHECKS"/surface_diff.py --baseline baseline/surface.json --ledger ledger.toml --vocabulary vocabulary.toml a.json
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-EVO-01 | Classify every change between the last release's dump and the current one with the classification table below, and resolve each non-INFO change with a `ledger.toml` row (`rule` = the change code, plus `pointer` and `reason`), and each change that stays breaking after review with a breaking marker commit (`type!:` or a `BREAKING CHANGE:` footer). | Ad hoc calls miss breaks. One measured CLI's 78-row ledger downgraded 6 of 7 new-edge changes only because each carried a written reason, and the same CLI removed 3 commands with no row at all. | `surface_diff.py`: codes G05, G08, G10, G11, G12 and R01 to R03 with no ledger row fail, and a ledger row that matches no change fails as stale. Marker commit: see block ARGS-EVO-01. | MUST |
| ARGS-EVO-02 | Remove or rename a command, an alias (hidden included), a long flag, a short letter, a choice value or an env var only through a deprecation window (ARGS-EVO-06) or, before 1.0, a hard break that meets ARGS-EVO-09. | A rename is a removal plus an addition (AIP-180), and scripts and agents keep the old spelling for years. One measured CLI dropped 3 commands and 25 flags in 3 weeks with no window. | `surface_diff.py`: codes G01, G02, G03 and G13 with no ledger row fail. A removal stays BREAKING after its window closes, so the closing release carries one `[[break]]` row; a command hidden inside its baseline `window` row is a note, not a finding. A removed choice reports as G05 under ARGS-EVO-01. | MUST |
| ARGS-EVO-03 | Change a default (of a flag, env var, output channel, pager or interactivity) only in a breaking release, and ship a flag or setting in that release that restores the old value. | A script that never passed the flag changes behaviour with no error. AIP-180 says a default change "must not be done"; AWS CLI v2 shipped 7 in a major, each with an opt-back switch. | `surface_diff.py`: code G09 with no ledger row fails, and the row's `reason` names the restoring switch. A help walk never prints a switch default: G09 needs parser-model dumps on both sides. | MUST |
| ARGS-EVO-04 | Add new input as optional with the old behaviour as its default, and never make an existing argument required, insert an operand before an existing one, or narrow arity or value type. | A new required argument breaks every existing call (AIP-180, the GitHub API breaking-change list). | `surface_diff.py`: codes G04, G06 and G07 with no ledger row fail. | MUST |
| ARGS-EVO-05 | **pinned** (all of 0.x is one major line) Never reassign a short letter, a retired long name or a retired command name to a different meaning within a major line. | A reused name turns a loud tombstone into silent wrong behaviour. Agent training data lags any window: one measured CLI's installed release lags its docs by two minors. | `surface_diff.py`: a current spelling equal to a baseline `removed` row, or a short letter bound to a different long than in the baseline, fails; no ledger row or exemption acknowledges it. One run checks the baseline only, so run it once per tagged dump of the line. | MUST |
| ARGS-EVO-09 | Hard-break a spelling without a window only before 1.0, and only when (a) it shipped only in 0.x, (b) a repository sweep finds zero uses, (c) an ARGS-EVO-08 tombstone ships, (d) a `retirements.toml` or ledger row records it, and (e) the tool parses no dual form. | semver item 4 allows the break, but without (c) and (d) a caller cannot recover. 2 of 2 measured Rust CLIs broke this way in one month, one with no tombstone and one with no machine-readable record. | `surface_diff.py` fails a G01, G02, G03 or G13 removal at 1.0.0 or later with no baseline `window` row. (b) block ARGS-EVO-14, (c) block ARGS-EVO-08. Reach: Read: the who-can-observe-it test. Needs `tool_version` in both dumps. A parser-model export carries it; for a help or AST dump pass `--tool-version X.Y.Z` (the version you ran) to `surface_dump.py`. Without it both rows print `did not run (field tool_version not comparable)`. | MUST |
| ARGS-EVO-10 | **pinned** Publish the version policy in the stability document (from 1.0: deprecation minor, removal major, additive minor, docs patch; before 1.0: any break minor, deprecation or addition patch or minor) and raise every release at least to its highest change class. | semver 2.0.0 gives no rule for 0.y.z, so a caller cannot tell whether `^0.7` is safe. | `surface_diff.py` fails a BREAKING change, acknowledged or not, when `tool_version` did not raise the major (1.0.0 or later) or the minor (before 1.0.0). Policy text: see block ARGS-EVO-10. Needs `tool_version` in both dumps. A parser-model export carries it; for a help or AST dump pass `--tool-version X.Y.Z` (the version you ran) to `surface_dump.py`. Without it both rows print `did not run (field tool_version not comparable)`. | SHOULD |
| ARGS-EVO-22 | Ship the replacement spelling in the same release as the first warning, or earlier. | A warning that names a spelling the caller's version lacks cannot be acted on. AWS shipped `ecr get-login-password` in v1.17.10, long before `get-login` left. | `surface_diff.py` fails a `window` row new in the current dump whose `new` spelling the current dump lacks. | SHOULD |

```sh
# ARGS-EVO-01: marker commits since the last release; 0 with a BREAKING change in the diff is the finding
git log --format='%s%n%b' "$LAST_TAG"..HEAD | grep -c -E -e '^[a-z]+(\(.+\))?!:' -e '^BREAKING CHANGE:'
# ARGS-EVO-10: each of the three counts must be at least 1; no output at all means no stability document
for p in 'breaking.*(major|minor)' 'deprecat.*minor' '(before|pre-) ?1\.0'; do git ls-files -z --cached --others --exclude-standard -- ':(glob,icase)**/stability.md' | xargs -0 -r grep -c -i -E -e "$p" --; done
```

## Classification table

Input to ARGS-EVO-01. Before 1.0, shift each level down one step (major becomes minor, minor becomes patch or minor).

| Change | Class | Level from 1.0 | `surface_diff.py` code |
|---|---|---|---|
| Command, long flag, alias (hidden too) or env var removed, renamed or moved under a new parent, old spelling dead | breaking (removal plus addition) | major | G01, G02, G13 |
| Renamed, old spelling working and warning (ARGS-EVO-06) | additive (deprecation) | minor | none: a `window` row |
| Short letter removed, or reassigned (silent, the worst case) | breaking | major | G03; reassignment ARGS-EVO-05 |
| New required argument, argument made required, operand inserted, arity or type narrowed, input choice removed | breaking | major | G04, G06, G07, G05 |
| Default changed | breaking | major | G09 (parser-model dumps only) |
| `equals_required` on, hyphen values off, flag no longer global, output mode changed | breaking | major | G11, G08, G12 |
| Exit code removed, renamed or renumbered | breaking | major | R01, R02, R03 |
| New `requires` or `conflicts` edge on an existing flag | needs review | minor once reviewed | G10 |
| Choice added to a value the tool also emits | needs review (additive only if the stability document says to tolerate unknown values) | minor | INFO; read it |
| New optional flag, command, trailing optional operand, short letter, env var or choice; wider arity | additive | minor | INFO |
| Help rewording / help sentence that states a rule | doc / needs review (ARGS-EVO-18) | patch / major | D01 |
| Same spelling, different behaviour; precedence or env meaning changed | breaking | major | none: ARGS-EVO-17 |
| Experimental node changed | exempt | minor | INFO when the baseline says `experimental` |

## Warning, tombstone and switch probes

No script runs these. Run them per `retirements.toml` row against the version under test, from an empty temporary directory with `HOME` set to an empty directory and stdin from `/dev/null`. The blocks use the row `old = "package upload"`, `new = "package push"`; substitute each row's spellings. Use the row's cheapest safe invocation, never `--help`: clap returns from `--help` before a post-parse warning prints. A command that needs a network or a workspace is compared with the new spelling's exit, not with 0.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-EVO-06 | **pinned** (line format) Make a deprecated spelling behave exactly like its replacement (same stdout, same exit code) and print exactly one stderr line per deprecated spelling per invocation, `warning: <old> is deprecated and will be removed in <X.Y.Z>; use <new>`, never on stdout and in every output mode, a JSON run included (a schema-defined `warnings` array may carry it as well). | Framework defaults omit the version (argparse 3.13, pflag) or the replacement (argparse, Click 8.5.1), and a clap 4.6 alias prints nothing. oclif drops the warning under `--json`, so an agent that always passes it never sees it. A warning on stdout corrupts `--format json`. | See block ARGS-EVO-06: plain and `--format json` runs give equal stdout and exit, one matching stderr line, and parsing JSON. Two deprecated spellings in one call print two lines (Click 8.5.1 printed one). | MUST |
| ARGS-EVO-08 | Make a retired spelling print `error: <old> was removed in <X.Y.Z>` and a last line `help: use <new>` (or `help: no replacement (<reason>)`) on stderr, with empty stdout (machine mode: only the UX-AGENT-03 error document), exit the usage code for an argv spelling or 78 for an env or config spelling, resolve it before typo suggestion and plugin dispatch, and keep it for at least 2 releases. | A generic parse error gives no path forward: ruff 0.17.5 answers a removed flag with an unrelated typo hint, one measured CLI answers a removed command with a plugin install hint, and 2 of 2 measured Rust CLIs ignore a removed env var and exit 0. | See block ARGS-EVO-08, for every `removed` row and every spelling the baseline dump has and the current one lacks: exit code, first and last stderr lines, empty stdout, no typo or install hint. | MUST |
| ARGS-EVO-12 | **pinned** Honour `<TOOL>_DEPRECATIONS=allow\|warn\|deny` (default `warn`, or the tool's existing warnings switch), where `deny` makes a deprecated spelling behave as retired (ARGS-EVO-08), `allow` drops the warning with byte-equal stdout, and no JSON mode drops the `warn` line. | Warnings go unseen in CI and turn fatal when promoted (cargo issue 13629), and no measured tool ships such a switch. `deny` in agent harnesses and CI turns a stale spelling from memory into a loud error at once. | See block ARGS-EVO-12: `deny` meets the ARGS-EVO-08 contract, `allow` prints nothing on stderr with the new spelling's stdout and exit, `warn` with `--format json` keeps the stderr line. | SHOULD |

```sh
# ARGS-EVO-06 plain: both exits equal, cmp prints nothing, grep prints 1
"$BIN" package upload ./pkg >old.out 2>old.err; echo "old exit $?"
"$BIN" package push ./pkg >new.out 2>new.err; echo "new exit $?"; cmp old.out new.out
grep -c -E -e '^warning: .+ is deprecated and will be removed in [0-9]+\.[0-9]+\.[0-9]+; use .+$' old.err
# ARGS-EVO-06 JSON: jq exits 0 and the stderr line is still there
"$BIN" --format json package upload ./pkg 2>old.err | jq -e . >/dev/null; grep -c -e '^warning: ' old.err
# ARGS-EVO-08 argv: exit is the usage code, stdout empty, first and last stderr lines match, the last grep prints nothing
"$BIN" package upload ./pkg >tomb.out 2>tomb.err; echo "exit $?"; test -s tomb.out && echo "finding: stdout"
head -n 1 tomb.err | grep -E -e '^error: .+ was removed in [0-9]+\.[0-9]+\.[0-9]+$'
tail -n 1 tomb.err | grep -E -e '^help: (use .+|no replacement \(.+\))$'
grep -i -e 'unrecognized' -e 'unexpected argument' -e 'similar' -e 'install' tomb.err
# ARGS-EVO-08 env: a removed variable exits 78 with the same two lines
MYTOOL_OLD_SETTING=1 "$BIN" about >tomb.out 2>tomb.err; echo "exit $?"
# ARGS-EVO-12: deny gives the ARGS-EVO-08 contract; allow is silent; warn keeps the line in JSON mode
MYTOOL_DEPRECATIONS=deny "$BIN" package upload ./pkg; echo "exit $?"
MYTOOL_DEPRECATIONS=allow "$BIN" package upload ./pkg >allow.out 2>allow.err; test -s allow.err && echo "finding: stderr"; cmp allow.out new.out
MYTOOL_DEPRECATIONS=warn "$BIN" --format json package upload ./pkg 2>&1 >/dev/null | grep -c -e '^warning: '
```

## Registry, help listing and experimental marks

`python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml surface.json` decides the dump half of each row. `deprecated`, `hidden` and `stability` are lost on a help walk, so these rows need a parser-model dump.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-EVO-07 | List every deprecated, retired and hidden spelling in one `retirements.toml` beside the dump (`old`, `new`, `status` of `window`, `removed` or `internal`, `since`, `removal`, and `reason` `plumbing` or `synonym` for an `internal` row), never as a `vocabulary.toml` table. | A spelling that is not a row cannot be swept, probed or retired. One measured CLI has 7 unclassified hidden items, another 8 hidden flags and 3 hidden commands, and npm 11.20.0's hidden `isntall` alias works with no listing. | `surface_lint.py`: a deprecated or hidden node with no row whose `old` names it fails. Aliases are found by source parse only, since no help walk lists a hidden alias: see block ARGS-EVO-07 and map each hit to one row. | SHOULD |
| ARGS-EVO-13 | Hide a deprecated spelling from help, and where the framework keeps it listed (argparse 3.13 `deprecated=True`, Click, a visible clap arg) write its help line to start with `(Deprecated: use <new>)`. | An unmarked deprecated flag in help is a copy source for agents: argparse 3.13 lists it with no marker, and cargo 1.100.1 `--all` carries "(deprecated)" in help with no runtime warning. | `surface_lint.py`: a deprecated node that is not hidden fails; a listed node that carries the prefix takes an `exemptions.toml` row. | SHOULD |
| ARGS-EVO-15 | Mark experimental surface three ways (a help line starting `(experimental)`; a gate that fails loudly when the surface is used without being enabled, with the usage code for an argv token and 78 for env or config, also on builds that ignore the gate; an entry in the stability document) and never deprecate a stable spelling in favour of an experimental one. | A help word is a label, not a gate: one measured CLI ships `--progress json` with no gate. cargo silently ignores `[unstable]` on stable while its CLI gate fails loudly. Kubernetes rule 5c forbids deprecating toward a less stable element. | `surface_lint.py`: a node with `stability = "experimental"` whose help does not start `(experimental)` fails. Gate: see block ARGS-EVO-15. | SHOULD |

```sh
# ARGS-EVO-07: every hide, alias and deprecation site maps to one retirements.toml row
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.go' ':(glob)**/*.py' ':(glob)**/*.ts' \
  | xargs -0 -r grep -H -n -E -e 'hide *= *true' -e 'alias(es)? *=' -e '\.(visible_|short_)?alias(es)?\(' -e 'Mark(Hidden|Deprecated|ShorthandDeprecated)\(' -e 'Deprecated:' -e 'argparse\.SUPPRESS' -e 'deprecated *=' -e '\.hideHelp\(' -e 'deprecateAliases' --
# ARGS-EVO-15: without the gate, a non-zero exit and a stderr line naming the gate; set GATE_KEY to its name
"$BIN" build --progress json 2>gate.err; echo "exit $?"; grep -c -F -e "$GATE_KEY" gate.err
```

## Windows and repository sweeps

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-EVO-11 | **pinned** Name the removal release when a window opens, and keep the window open at least 2 minor releases and 120 days on 0.x, or 2 releases and 12 months from 1.0, whichever is longer (an admin-facing daemon, mirror or bot may use 1 release and 6 months from 1.0). | A fast release cadence shrinks "2 releases" to days (Kubernetes rule 5a). 120 days sits at Salesforce CLI's 4-month minimum and just above ruff's shortest measured removal (119 days). | See block ARGS-EVO-11: from the first tag that carried the row to the `removal` tag, count days and releases against the thresholds. | SHOULD |
| ARGS-EVO-14 | Sweep docs, CI, scripts, installers, skills, examples and tests outside the deprecation tests for every `old` spelling in `retirements.toml`, and fail on any hit. | Agents and humans copy from in-repo examples, so one stale snippet re-teaches the old spelling; one measured CLI runs this sweep as a lint test. | See block ARGS-EVO-14, once per row. Match the whole invocation (`mytool run`), never the bare word. | SHOULD |
| ARGS-EVO-16 | In docs, skills and agent instructions, cite a spelling with its first version and a probe (`mytool consent allow`, mytool >= 1.3.0, probe `mytool consent --help`) plus a `verified: <date> against <tool> <version>` stamp, and state both spellings with the version boundary while both are live. | Installed binaries lag the docs: one measured CLI's installed release is two minors behind and rejects the command its docs teach, and its dev build reports the previous release's version. | Run each cited command path with `--help` against the oldest release the doc supports; a failing run with no version clause beside the citation fails. | SHOULD |
| ARGS-EVO-20 | **pinned** (12 months) Close every window: once the released version reaches `removal`, or 12 months pass from the first tag carrying the warning with no `removal` named, turn the `window` row into `removed` with an ARGS-EVO-08 tombstone, or into a documented synonym (`internal`, reason `synonym`, no warning). | Open-ended deprecation teaches both spellings to every model: uv 0.13.9 `--isolated` had warned for 864 days and `--index-url` for 785 with no removal release (2026-12-11). | See block ARGS-EVO-11: fail when the latest release tag is at or past `removal`, or when no `removal` is named and the first warning tag is over 365 days old. | SHOULD |

```sh
# ARGS-EVO-11, ARGS-EVO-20: the commit that opened the window is the first line; set OPENED to its hash
git log --reverse --format='%h %ad' --date=short -S'old = "package upload"' -- retirements.toml
git tag --contains "$OPENED" --sort=creatordate --format='%(creatordate:short) %(refname:short)'
git tag --sort=-v:refname --merged HEAD | head -n 1
# ARGS-EVO-14: set OLD to one row's whole old invocation; excludes the registry, changelogs and deprecation tests; any hit is a finding
git ls-files -z --cached --others --exclude-standard -- ':(exclude)retirements.toml' ':(exclude,glob)**/CHANGELOG*' ':(exclude,glob)**/*deprecat*' \
  | xargs -0 -r grep -H -n -F -e "$OLD" --
```

## Read, never computed

These rows report `unverified: reading heuristic <RULE>` and never count toward a pass rate.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| ARGS-EVO-17 | Treat a behaviour change behind an unchanged spelling as breaking, and record it as a `semantic` ledger row with a breaking marker commit. | Dump diffs cannot see a changed meaning: AWS CLI v2 turned an empty changeset from exit 255 to 0, and one measured CLI turned a single-path env var into a path list. | Read: the same-argv-different-outcome test. Does a recorded invocation give a different stdout, exit code or side effect on the new build? | SHOULD |
| ARGS-EVO-18 | Record each help-text change as `semantic` (breaking) when it changes a stated default, range, unit, exit code or required-ness, and as `doc` when it only rewords. | Help is contract only where it states a rule: one measured CLI's 78-row ledger holds 46 `doc` and 16 `semantic` rows, and an unflagged reworded default ships a silent break in a patch. | Read: the would-a-caller-act-differently test over each `surface_diff.py` D01 change; the answer is the ledger row's `rule`. | CONSIDER |
| ARGS-EVO-23 | Write each warning and tombstone so an agent can rewrite the call from that line alone: name the replacement as a spelling the caller can type, the removal release, and any argument the caller must carry over. | argparse and Click defaults name none of these, and pflag names only what the author wrote. One measured CLI's tombstone passes by echoing the caller's value into the replacement; another's points to a plugin install. | Read: the rewrite-from-this-line test over the stderr lines the ARGS-EVO-06 and ARGS-EVO-08 blocks captured. | SHOULD |

## Judgment tests

| Test (row) | Question | How to answer | Passes | Fails |
|---|---|---|---|---|
| Who can observe it? (ARGS-EVO-09) | Does any released artifact, doc snippet, installer line, CI file or skill use the old spelling? | 1. List the tags that shipped it. 2. Run block ARGS-EVO-14 over the repository and the published docs and installers of those tags. 3. Any hit means observable: open a window instead. | A 0.x flag used only by its own tests, removed with a tombstone and a registry row | A command taught in the README quick start or an installed skill |
| Same argv, different outcome? (ARGS-EVO-17) | Does an unchanged invocation now give a different stdout, exit code or side effect? | 1. Collect recorded invocations of the changed command (tests, doc examples, CI calls). 2. Run each on the old and the new build from the same scratch state. 3. Any difference is breaking: add a `semantic` row. | A faster algorithm with byte-equal output | `MYTOOL_CONFIG` now splits on `:`, so a path containing `:` breaks |
| Would a caller act differently? (ARGS-EVO-18) | After reading the new help, would a script author or agent pass different arguments or expect a different result? | 1. Diff the old and the new text. 2. Mark every default, range, unit, exit code or required-ness statement. 3. A changed marked phrase is `semantic`, anything else `doc`. | "Print the package list" becomes "List packages" | "Exits 1 when nothing matched" becomes "Exits 0 when nothing matched" |
| Can an agent rewrite the call from this line alone? (ARGS-EVO-23) | Is the stderr line enough to produce a working call with no docs? | 1. Take the line and the original argv. 2. Rewrite the argv using only the line. 3. Run the rewrite: it parses and does the same work. | `help: use --version 1.2.0`, carrying the caller's value | `error: unrecognized subcommand 'run'` followed by a plugin install hint |

## Examples

A clap alias is a silent synonym, not a deprecation (ARGS-EVO-06, 07). The right form is a hidden variant that warns, then forwards:

```rust
#[arg(long, alias = "url")]  // wrong: nothing prints, nothing can be retired
registry: Option<String>,

// right: a hidden old spelling in the struct, then in main after Cli::parse()
#[arg(long = "url", hide = true)]
url_deprecated: Option<String>,

if let Some(v) = cli.url_deprecated.take() {
    eprintln!("warning: --url is deprecated and will be removed in 0.9.0; use --registry");
    cli.registry.get_or_insert(v);
}
```

argparse 3.13 `deprecated=True` prints a line with no replacement and no version, and keeps the flag in help (ARGS-EVO-06, 13):

```python
p.add_argument("--legs", deprecated=True)  # wrong
# right: hidden, with the full line on stderr
p.add_argument("--legs", dest="legs_old", help=argparse.SUPPRESS)
if (args := p.parse_args()).legs_old is not None:
    print(
        "warning: --legs is deprecated and will be removed in 0.9.0; use --limbs", file=sys.stderr
    )
    args.limbs = args.legs_old
```

A removed flag that falls through to the parser's typo hint, then the ARGS-EVO-08 tombstone resolved before suggestion:

```text
error: unexpected argument '--show-source' found
  tip: a similar argument exists: '--show-files'

error: --show-source was removed in 0.5.0
help: use --output-format full
```

## What agents get wrong here

1. **Stale spelling from memory or docs.** Training data, the installed binary and the docs disagree, and the agent uses whichever it saw last, or cites a version boundary it never probed. Caught by ARGS-EVO-12 (`deny` in harnesses and CI), ARGS-EVO-16 and ARGS-EVO-08. Probe `<tool> <path> --help` before the first use of a spelling.
2. **Rename treated as a refactor.** The agent edits the definition and deletes the old spelling in the same change. Caught by ARGS-EVO-02 and the ARGS-EVO-08 run over old-minus-new spellings.
3. **Silent alias presented as a deprecation.** A clap `alias`, `hide = true` or pflag `MarkHidden` called "deprecated". Caught by ARGS-EVO-07 (source parse) and ARGS-EVO-06 (no warning line fails).
4. **Half a message.** The warning or tombstone lacks the replacement, the version, the `help:` line or the right stream, or the parser's typo hint wins. Caught by the ARGS-EVO-06 and ARGS-EVO-08 regexes and ARGS-EVO-23.
5. **Silent semantic drift.** A "safer" default flipped in a minor, the next free short letter reused, a required flag added as a bug fix, a removed env var ignored, a reworded default in help. Caught by ARGS-EVO-03, 04, 05, 08 (env), 17 and 18.
6. **Warning treated as noise.** Every measured framework exits 0 on a deprecated spelling, so the agent ignores stderr and writes the old spelling into scripts. Caught by ARGS-EVO-06 (JSON-mode clause), 12 and 14. On any `warning: ... deprecated` line, rewrite the call with the named replacement before continuing.
7. **Both spellings look live.** An open-ended window keeps both in training data for years. Caught by ARGS-EVO-20 and ARGS-EVO-13.
8. **Instability marked in prose only.** "experimental" in a help sentence, or a gate a stable build ignores. Caught by ARGS-EVO-15. Never commit an experimental flag to a script unless the repository's config enables its gate.
