---
title: Document shape, presence and bytes
summary: JDOC-SHAPE rows for the object root, items and paging, null versus absent versus empty, empty results against not-found, byte form and key order, JSON Lines framing, the check-script finding record, the family error document and canonical form for hashing, with the sample lint, schema lint and probes that decide them
---

# Document shape, presence and bytes

Owns what one machine document looks like once a command has decided to emit it: the object root and its `items`, when a field is `null`, absent or empty, how an empty result differs from a missing entity, how paging ends, which bytes go out and in which key order, how a JSON Lines stream starts and ends, the check-script finding record, the family error document, and when a hash runs over canonical JSON. Rows JDOC-SHAPE-01 to 35; 07 and 28 are retired, 33 and 34 were never minted, 14, 19, 21 and 32 are not shipped (19's rerun is the second half of the JDOC-SHAPE-18 block), and no number is reused. Siblings in this skill own the neighbours: key and enum case, the discriminator `type`, timestamps, path classes, duplicate keys and non-finite numbers are `naming-and-encoding.md` (JDOC-NAME); the `schema_version` marker, the bump table and legacy migration are `versioning.md` (JDOC-EVO); schema classes and the `llm-portable` profile are `json-schema.md` (JSCH); `--format`, colour in JSON and machine mode after a parse failure are `flag-env-config.md` (SEAM-20, 23); the usage exit class is `family-vocabulary.md` (FAM-VOC-10); the strict loader, exemptions and the break ledger are `checks.md` (FAM-GATE). Shipped rows cited, never restated: UX-AGENT-03 (one document on every exit path), UX-AGENT-04 (marker and schema), UX-AGENT-06 (bounded lists, `truncated`), UX-AGENT-07 (the permissive stream reader), UX-AGENT-09 and 10 (error fields, retry verdict), UX-ACT-13 (`--dry-run`), UX-TEXT-12, DATA-DET-01 and 03. Every row binds family tools, the ones listed in `vocabulary.toml`; a foreign tool's hits print as `info:` notes, and a document whose format a third-party spec defines (SARIF, CycloneDX, OCI) is exempt as a whole through one `[json].mirrors` line, never key by key.

Contents: [Dates and versions](#dates-and-versions) · [Running the checks](#running-the-checks) · [Root, lists and empty results](#root-lists-and-empty-results) · [Presence](#presence) · [Bytes, order and hashing](#bytes-order-and-hashing) · [Streams and finding documents](#streams-and-finding-documents) · [The error document](#the-error-document) · [Judgment tests](#judgment-tests) · [Examples](#examples) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

| Fact | Source and date | Re-check |
|---|---|---|
| npm 11.20.0: `view --json` returns an array, an object or a bare string for one query depending on the match count; `ls` returns the tree plus a top-level `error` at exit 1; `ls --json --prefx` exits 0 with `{}` | measured 2026-12-11 | each npm major |
| docker 29.10.0: booleans as strings (`IPv4: "false"`), `<none>` written as `\u003cnone\u003e`, `ps --format json` with no match writes 0 bytes, `inspect missing` writes `[]` with exit 1 | measured 2026-12-11 | each docker major |
| ruff 0.17.5: JSON output ends without a newline; `edits[].content: ""` is a real empty replacement | measured 2026-12-11 | each ruff minor (pre-1.0) |
| gh 2.105.0: `--json` on a pty is coloured and sends terminal queries; piped it is compact and clean | measured 2026-12-11 | 12 months |
| cargo 1.100.1: `build --message-format json` flips `fresh` only after an input changes; `build-finished` is the terminal record | measured 2026-12-11 | 12 months |
| serde emits `null` for `None` unless `skip_serializing_if`; serde_json `Map` is sorted unless `preserve_order`; Python `json` defaults `ensure_ascii=True` and `allow_nan=True`; Go `encoding/json` v1 marshals a nil slice to `null` and escapes `<>&` unless `SetEscapeHTML(false)` | docs.rs, docs.python.org, pkg.go.dev, fetched 2026-12-11 | each serde_json major, Python minor, Go minor |
| Sorted compact `json.dumps` and RFC 8785 JCS differ in 13 of 22 cases (numbers, integers above 2^53, astral key order) | measured, Python 3 stdlib, 2026-12-11 | each Python minor |
| RFC 8259, 7493, 7464, 8785 and 9457; AIP-158, 180, 193; SARIF 2.1.0 Appendix F; Zalando #122 to 124 | fetched 2026-12-11 | stable; re-check on a superseding document |

Gap: number output under a decimal-comma locale (`de_DE.UTF-8`) is unmeasured; the claim that locale never changes numbers rests on serde_json and Python `json` making no locale calls.

**Pinned defaults** (an adopter overrides each once: a `vocabulary.toml` value where the template has one, else a `[[pin]]` row in `exemptions.toml` with a decision file): presence policy `omit` (`[json.presence].policy`); the collection name `items`; `next_cursor`, absent on the last page; the family byte form (UTF-8 with literal non-ASCII, no BOM, one trailing `\n`, 2-space indent up to 64 KiB, compact above); `key_order = "declaration"` with `schema_version` first; stream records `type`, `start`, `end`, `ok`; the error envelope of JDOC-SHAPE-25; the `[error_kinds]` map to the UX-AGENT-09 classes.

## Running the checks

`CHECKS=.claude/skills/cli-json-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/cli-json-reference/checks` when installed globally). `BIN` is the binary; `TOOL` is its `[[tool]].name`; before a binary probe, `set -- "$BIN" group leaf` so that `"$@"` is the command under test. `FIX` holds fixture directories `zero`, `one` and `many` (N past one page). `OUT` is the directory of the output types. `W` is an empty scratch directory. `cases.toml` lists per JSON-emitting leaf a `success` and a `usage` case always, `not_found` when it takes a required operand, and `empty` when it takes none.

```sh
python3 -I "$CHECKS"/json_sample_lint.py --cases cases.toml --vocabulary vocabulary.toml -- "$BIN"
python3 -I "$CHECKS"/json_sample_lint.py --tool "$TOOL" --vocabulary vocabulary.toml out.json stream.jsonl
python3 -I "$CHECKS"/schema_lint.py --contract contract.toml --vocabulary vocabulary.toml
python3 -I "$CHECKS"/schema_diff.py --contract contract.toml --baseline baseline --ledger ledger.toml
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml
```

Each script exits 0 clean, 1 on findings, 2 on a usage error or a broken input, and names the JDOC-SHAPE row on every finding line. File mode has no exit code, so exit-dependent halves print `did not run: JDOC-SHAPE-NN (exit code)`, which is never a pass. Findings for rows 03, 04, 16, 24 and 31 carry their whole fix in the message; those rows are not tabled here.

## Root, lists and empty results

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-SHAPE-01 | Emit every new machine document as one JSON object whose root type and top-level key set depend on the command and its flags only, never on how many entities matched, so one match is a one-element `items`. | A bare array cannot gain `truncated` or `warnings` without a break: 9 or 10 of 14 measured check scripts emit one, and npm 11.20.0 `view` switches between array, object and string by match count. | `json_sample_lint.py --cases cases.toml --vocabulary vocabulary.toml -- "$BIN"`: not one JSON value, a non-object root, or `empty output`. Match count: see block JDOC-SHAPE-01. | MUST |
| JDOC-SHAPE-02 | Name the collection `items` when a `report` command's primary result is one homogeneous sequence of records, and give it only envelope siblings (`truncated`, `total`, `next_cursor`, `warnings`, `dry_run`, per-source status) (**pinned**). | A generic consumer pages on one key; one measured CLI names 44 of 62 root arrays ad hoc. | `schema_lint.py --contract contract.toml`: a `role = "report"` root with one array property and no other payload, not named `items`. Read: homogeneous-sequence test for roots with more payload. | SHOULD |
| JDOC-SHAPE-12 | Answer a range, glob, pattern or filter with no matches with exit 0 and `"items": []`, and an exact name, exact version or missing path operand with a non-zero `not_found` error document; a batch returns one row per input with `status` `found` or `not_found`. | One measured CLI exits 0 with `tags: []` for an absent name and warns on stderr only; docker 29.10.0 `inspect missing` prints `[]` with exit 1. | `json_sample_lint.py --cases cases.toml ...`: an `empty` case not exit 0 with `items == []`. Absent half: see block JDOC-SHAPE-12. Read: entity-or-set test. A grep-family tool whose documented exit 1 means "no match" records a `[[pin]]`, and then exit 1 carries no error document and stdout still holds the complete empty result. | MUST |
| JDOC-SHAPE-13 | Carry `warnings` (always present, `[]` when clean, objects `{code, message}`) or per-source `ok` and `error` in every command that can return a partial result, and never report a degradation on stderr only. | Agents discard stderr, so an empty list from a failed source reads as "nothing exists": one measured CLI reports source failures on stderr only. | See block JDOC-SHAPE-13. Read: empty-versus-failed test. | SHOULD |
| JDOC-SHAPE-15 | Return cursor continuation as an opaque non-empty string `next_cursor` that is absent on the last page, never `""` or `null`, and loop until the key is absent, never until `items` is empty (**pinned**). | Three end signals circulate (AIP-158 `""`, Azure absent, JSON:API absent or `null`), and a page can be empty before the end. | `schema_lint.py --contract contract.toml`: `next_cursor` not a string with `minLength` 1, or nullable. Walk: see block JDOC-SHAPE-15. | SHOULD |

```sh
# JDOC-SHAPE-01: the three lines print the same type and key list
cd "$FIX"/zero && "$@" --format json | jq -c '[type, keys]'
cd "$FIX"/one && "$@" --format json | jq -c '[type, keys]'
cd "$FIX"/many && "$@" --format json | jq -c '[type, keys]'
# JDOC-SHAPE-12: exit 0, or an absent name beside an empty array with no status, is the finding
"$@" nonesuch/zz-absent --format json; echo "exit $?"
"$@" zz-no-such-path --format json; echo "exit $?"
# JDOC-SHAPE-13: with one source down and stderr discarded, jq must print true
"$@" --format json --offline 2>/dev/null | jq -e '(.warnings | length > 0) or any(.sources[]?; .ok == false)'
# JDOC-SHAPE-15: repeat, passing c back through the tool's cursor flag, until c is "ABSENT"; "" or null is the finding
"$@" --format json --limit 1 | jq -c '{n: (.items | length), c: (if has("next_cursor") then .next_cursor else "ABSENT" end)}'
```

## Presence

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-SHAPE-05 | Declare the presence policy once in `vocabulary.toml` (`[json.presence].policy`, `omit` or `null`, `omit` by default (**pinned**)), and record each field-level exception as an `opaque_paths` entry or an exemption, never in a code comment. | Agents copy the nearest example: one measured CLI omits 169 of 172 optional fields and its sibling emits `null` on 70 of 70, so an undeclared policy is guessed. | `surface_lint.py --vocabulary vocabulary.toml`: no `[json.presence].policy` and a family `[[tool]]` row without `presence`. | SHOULD |
| JDOC-SHAPE-06 | Follow the declared policy: under `omit`, skip every unset optional field and emit no `null` outside `opaque_paths`; under `null`, emit every declared optional key in every document and keep skip attributes out of the output types. | serde and pydantic emit `null` by default; under `null`, one omitted key reads as "older producer". | `json_sample_lint.py --cases cases.toml ...`: a `null` at a pointer no `opaque_paths` pattern matches (`omit`). Under `null`: see block JDOC-SHAPE-06. | MUST |
| JDOC-SHAPE-08 | Emit `items` and every collection added from now on as `[]` when empty, never `null` and never omitted, and list each array property in the writer schema's `required`. | Go `encoding/json` v1 marshals a nil slice to `null`; SARIF 2.1.0, JSON:API and Zalando #124 all require `[]` so a consumer tests one state. | `json_sample_lint.py --cases cases.toml ...`: `items` or `warnings` not an array. `schema_lint.py --contract contract.toml`: in a `wire` or `lock` schema, an array property not required, or nullable. | SHOULD |
| JDOC-SHAPE-09 | Emit every boolean as the literal `true` or `false` and every count as an integer, never `null`, never omitted to mean `false` or zero, never `"true"`, `"0"` or 0/1, and give a real third state an enum with an `unknown` arm. | docker 29.10.0 emits `IPv4: "false"`, so `jq 'select(.IPv4)'` selects every network; one measured CLI sends `retryable` only as `true`. | `schema_lint.py --contract contract.toml`: in a `wire` or `lock` schema, a boolean or `_count` property not in `required`. Source: see block JDOC-SHAPE-09. Read: not-computed test. | MUST |
| JDOC-SHAPE-10 | Never use `""`, `0`, `-1` or `"none"` as a stand-in for "no value": use absence under `omit` and `null` under `null`; a legitimately empty value is a value, and the `llm-portable` profile maps its sentinel back before the value re-enters a family document. | `""` is a legal string, so an agent cannot tell "none" from "empty"; ruff 0.17.5 `edits[].content: ""` is a real empty replacement a scan cannot separate. | Read: stand-in test, for each string or number field whose description says "empty if", "blank" or "none". | SHOULD |
| JDOC-SHAPE-11 | Treat a presence flip on a shipped field (omit to `null`, `[]` to omitted, required to optional, `null` added or removed) as a breaking change bumped through JDOC-EVO-05. | AIP-180 calls a serialization change breaking, and under the `null` policy key presence carries meaning; agents "fix" the other policy silently. | `schema_diff.py --contract contract.toml --baseline baseline --ledger ledger.toml`: codes B03 and B11 without a ledger row. | SHOULD |

```sh
# JDOC-SHAPE-06, null policy only: every hit outside an opaque_paths field is the finding
git ls-files -z --cached --others --exclude-standard -- "$OUT" \
  | xargs -0 -r grep -H -n -E -e 'skip_serializing_if' -e 'omitempty' -e 'omitzero' -e 'exclude_none' --
# JDOC-SHAPE-09: an optional boolean or count in an output type is a candidate; Go *bool with omitempty too
git ls-files -z --cached --others --exclude-standard -- "$OUT" \
  | xargs -0 -r grep -H -n -E -e 'Option<bool>' -e 'Option<(u|i)(8|16|32|64|size)>' -e '\*bool .*omitempty' --
```

## Bytes, order and hashing

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-SHAPE-17 | Write a single document as UTF-8 without BOM, with exactly one trailing `\n`, escaping only `"`, `\` and control characters, 2-space indented up to 64 KiB and compact above by size only, and write the same bytes to a pipe and to a TTY (**pinned**). | ruff 0.17.5 ends without a newline, so `>>` concatenation gives `[][]`; 0 of 20 measured Python emitters pass `ensure_ascii=False`; docker 29.10.0 writes the tag `<none>` as `\u003cnone\u003e`, which a fixed-string grep for the tag misses. | `json_sample_lint.py --cases cases.toml ...`: BOM, a missing or doubled final `\n`, a `\r`, line 2 not two spaces, a `\uXXXX` escape of U+0020 or above. Pty and emit site: see block JDOC-SHAPE-17. | SHOULD |
| JDOC-SHAPE-18 | Emit fixed keys in declaration order with `schema_version` first, or in code-point order when `key_order = "sorted"` (**pinned**), sort dynamic-key maps and set-like arrays, give every array of records a documented sort key, and keep the order on every colour or TTY path. DATA-DET-03's `.sort_keys()` applies to `serde_json::Value` maps only, never to a struct-serialized root. A Python family tool declares `key_order = "sorted"` in its `[[tool]]` row, so PY-MODEL-06's `sort_keys=True` and this row agree. | Hash maps and filesystem walks flap between runs; one measured Rust CLI reorders keys on its colour path in 4 of 9 commands, so a pty harness and CI see different bytes. | `json_sample_lint.py --cases cases.toml ...`: keys out of code-point order under `sorted`. Source and rerun: see block JDOC-SHAPE-18. | SHOULD |
| JDOC-SHAPE-20 | Keep pids, wall-clock times, random IDs and machine-local paths out of documents unless the schema marks the field volatile, and write a portable path relative to a base the document declares, absolute only when the caller passed an absolute argument. | SARIF 2.1.0 Appendix F lists these as determinism killers; one measured CLI emits the absolute project path and the user's shell, which differ on every machine. | See block JDOC-SHAPE-20. | SHOULD |
| JDOC-SHAPE-35 | Hash RFC 8785 JCS bytes if and only if the verifier re-serializes the value, with no floats, no integer beyond ±9007199254740991, no trailing newline and a committed corpus of expected digests; hash stored bytes as stored when they travel with the hash, never hash the family byte form, and never use `json.dumps(sort_keys=True)` as a canonicalizer. PY-MODEL-06's `sort_keys=True` gives byte identity in one language only; a digest another language verifies takes JCS. | Sorted compact `json.dumps` and JCS differ in 13 of 22 measured cases, so the digest does not reproduce in another language; OCI and DSSE hash stored bytes. | Read: who-re-serializes test. Candidates: see block JDOC-SHAPE-35; each hit is recorded as `jcs` (and calls an RFC 8785 library) or `bytes-as-stored`. | SHOULD |

```sh
# JDOC-SHAPE-17: pty bytes equal piped bytes; on macOS use: script -q /dev/null "$@" --format json
"$@" --format json >"$W"/pipe.json
GH_PAGER=cat PAGER=cat timeout 30 script -qec "$* --format json 2>/dev/null" /dev/null </dev/null | tr -d '\r' >"$W"/pty.json
cmp "$W"/pipe.json "$W"/pty.json
# JDOC-SHAPE-17: a Python emit site without ensure_ascii=False (a multi-line call is a false positive)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | xargs -0 -r grep -H -n -E -e 'json\.dumps?\(' -- | grep -v -F -e 'ensure_ascii=False'
# JDOC-SHAPE-18: unordered sources reaching output, then two runs that must cmp equal
git ls-files -z --cached --others --exclude-standard -- "$OUT" \
  | xargs -0 -r grep -H -n -E -e 'Hash(Map|Set)<' -e 'os\.listdir\(' -e '\.iterdir\(' -e '\.rglob\(' -e 'glob\.glob\(' --
"$@" --format json >"$W"/a.json; "$@" --format json >"$W"/b.json; cmp "$W"/a.json "$W"/b.json
# JDOC-SHAPE-20: run from W with relative arguments; any line outside a volatile field is the finding
cd "$W" && "$@" --format json | jq -r '.. | strings' | grep -n -E -e '^/' -e '^[A-Za-z]:\\' -e '^[0-9]{4}-[0-9]{2}-[0-9]{2}T'
# JDOC-SHAPE-35: a hash within reach of a serializer
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.rs' ':(glob)**/*.go' \
  | xargs -0 -r grep -H -n -E -e 'sort_keys=True' -e 'hashlib\.' -e 'Sha256::' -e 'sha256\.' --
```

## Streams and finding documents

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-SHAPE-22 | Write a family stream as compact JSON Lines discriminated by `type`, opening with `{"schema_version":N,"type":"start",...}` before any other record and closing with exactly one `{"type":"end","ok":<bool>,...}`, and make a consumer that reaches EOF without `end` report `truncated (N complete records)` and exit non-zero (**pinned**). A stream a consumer may join mid-way (watch, follow) is out of scope of this row until a family tool ships one; record it as a `[[pin]]` naming its own framing. | No JSON Lines spec defines end of stream (RFC 7464 section 2.3), so a killed producer reads as a short success; cargo 1.100.1 `build-finished` and terraform's version-first stream are the precedents. | `json_sample_lint.py --tool "$TOOL" --vocabulary vocabulary.toml stream.jsonl`: a blank line, a record without `type`, no `start` first, not exactly one `end` last with a boolean `ok`, no final `\n`. Killed run: see block JDOC-SHAPE-22. | MUST |
| JDOC-SHAPE-23 | Make a check script's `--format json` output `{"schema_version":1,"findings":[{path, line?, column?, rule, severity, message}]}`, with `path` relative to the scanned root, `/`-separated and identical however `--root` is spelled, never the keys `page`, `file`, `where` or `location`, and the exit code, not an `ok` field, signalling findings. | 14 measured check scripts use 4 location keys and 0 markers, so no aggregator reads them all; 4 of 5 copy the `--root` spelling into `path`, so two runs over one tree differ. | `json_sample_lint.py --tool "$TOOL" --vocabulary vocabulary.toml out.json` on the script's failing fixture. Root spelling: see block JDOC-SHAPE-23. | MUST |

```sh
# JDOC-SHAPE-22: cut a long run short; the lint must report the missing end record, and your consumer must exit non-zero on cut.jsonl
timeout 2 "$@" --format json >"$W"/cut.jsonl
python3 -I "$CHECKS"/json_sample_lint.py --tool "$TOOL" --vocabulary vocabulary.toml "$W"/cut.jsonl
# JDOC-SHAPE-23: SCRIPT is the check script; the two documents must cmp equal
python3 -I "$SCRIPT" --format json --root "$PWD" >"$W"/abs.json; python3 -I "$SCRIPT" --format json --root . >"$W"/dot.json
cmp "$W"/abs.json "$W"/dot.json
```

## The error document

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-SHAPE-25 | Emit every machine-mode error as `{"schema_version","command","exit_code","error":{"kind","message","retryable","context",...}}` with `exit_code` equal to the process exit, `command` the resolved subcommand path (`""` when none resolved), `context` always an object, no `error.code` or `error.exit`, and no `null` anywhere, omitting `detail`, `hint` and `retry_after_seconds` when unset (**pinned**). | 4 envelope shapes shipped across 2 measured CLIs and 2 language rule sets, so an agent copying between them wrote the wrong keys; a nullable member forces every consumer to test two states. | `json_sample_lint.py --cases cases.toml ...` on the `not_found` and `usage` cases. `schema_lint.py --contract contract.toml`: a `null` under a `role = "error"` schema, or `exit` or `code` declared. | MUST |
| JDOC-SHAPE-26 | Take `error.kind` from the tool's closed, append-only `[error_kinds]` list mapped to the UX-AGENT-09 classes (**pinned**), give each kind one exit code across the family, and make `error.detail` a snake_case slug, never prose, and never printed as a code in human-mode text (UX-TEXT-12). | `temp_fail` and `temp-fail` split 2 measured CLIs; agents trained on RFC 9457 put prose in `detail`. | `json_sample_lint.py --cases cases.toml ...`: a kind outside `[error_kinds]`, a non-snake `kind` or `detail`, one kind on two exits. `schema_diff.py ...`: a kind or `detail` value removed (B05). | SHOULD |
| JDOC-SHAPE-27 | Send `error.retryable` on every error, `false` included (UX-AGENT-09(c)), compute it in one function of `(kind, detail)`, never of the exit code, and send a tool-specific boolean such as `forceable` on every error of that tool or on none. | One measured CLI never sends `retryable` and its sibling sends it only as `true`; an exit-75 cause can still be non-retryable (a stale lock). | `json_sample_lint.py --cases cases.toml ...`: an error document without `retryable`. Guarded insert: see block JDOC-SHAPE-27. Read: single-source test. | SHOULD |
| JDOC-SHAPE-29 | Put exactly one document on stdout on a non-zero exit, either the error document or a report of a command listed in `report_then_fail`, and give no report root a member named `error`. | npm 11.20.0 `ls` returns the tree plus a top-level `error` at exit 1, and a consumer that tests `has("error")` discards the tree. | `json_sample_lint.py --cases cases.toml ...`: a non-zero exit without one document, or with no `error` outside `report_then_fail`; exit 0 with a root `error`. `schema_lint.py --contract contract.toml`: a report root declaring `error`. | MUST |
| JDOC-SHAPE-30 | Render a parse error under `--format json` as the error document with `kind: usage_error` and the runtime's usage code (64, or 2 under argparse, never remapped per PY-CLI-05), and treat `--help` and `--version` as exit 0. | npm 11.20.0 `ls --json --prefx` exits 0 with `{}`, which an agent reads as "no dependencies"; one measured CLI prints plain usage with an empty stdout. | `json_sample_lint.py --cases cases.toml ...`: a `usage` case whose exit is outside `[exit.usage].class` or whose `error.kind` is not `usage_error`. | SHOULD |

```sh
# JDOC-SHAPE-27: a conditional insert or a skip-when-false attribute is the finding
git ls-files -z --cached --others --exclude-standard -- "$OUT" \
  | xargs -0 -r grep -H -n -E -e 'if [a-z_.]*(retryable|forceable)' -e 'skip_serializing_if = "(std::ops::)?Not::not"' -e 'skip_serializing_if = "is_false"' --
```

## Judgment tests

**Homogeneous-sequence test** (JDOC-SHAPE-02). Question: is the result one list of records of one kind? 1. Remove the envelope members. 2. One array of same-typed records remains: name it `items`. 3. A tree, a graph or several payload members: keep the domain names. Passes: `package list` returning `{schema_version, items, truncated}`. Fails: `{schema_version, packages: [...]}` for the same list; a dependency tree forced into `items`.

**Not-computed test** (JDOC-SHAPE-09). Question: does this boolean or count have a state beyond its values? 1. Ask what a consumer must do when the value was not computed. 2. Nothing different: emit `false` or `0` always. 3. Something different: make it an enum with an `unknown` arm. Passes: `"signature": "unknown"` while offline. Fails: `verified` omitted or `null` when the check did not run.

**Stand-in test** (JDOC-SHAPE-10). Question: does the consumer treat this value and absence as the same state? 1. Find what the description says the empty value means. 2. "None", "not set" or "unknown": use absence or `null` per the policy. 3. A real empty value or a documented default: keep it. Passes: `"replacement": ""` that deletes text. Fails: `"license": ""` meaning "no license found".

**Entity-or-set test** (JDOC-SHAPE-12). Question: does the operand name a thing or describe a set? 1. An exact name, an exact version or a path names a thing. 2. A range, glob, regex, substring or filter describes a set. 3. A missing thing is `not_found` with a non-zero exit; an empty set is exit 0 with `items: []`. Passes: `show foo@1.2.3` absent exits with `not_found`. Fails: `list nonesuch/x` exits 0 with `tags: []`; `view left-pad@9`, a range, returns a 404.

**Empty-versus-failed test** (JDOC-SHAPE-13). Question: can the caller tell "nothing matched" from "a source failed"? 1. Run with one source down and stderr discarded. 2. Read only stdout. 3. If it equals the clean empty run, the degradation is missing. Passes: `{"items": [], "sources": [{"name": "mirror", "ok": false, "error": "timeout"}]}`. Fails: `{"items": []}` plus a stderr warning.

**Single-source test** (JDOC-SHAPE-27). Question: is `retryable` decided in exactly one place? 1. Find every site that sets it. 2. All sites call one function of `(kind, detail)`. 3. A site that reads the exit code or sets the field in a branch fails. Passes: `fn retryable(kind, detail) -> bool` used by the renderer. Fails: `if exit == 75 { doc.retryable = true }`.

**Who-re-serializes test** (JDOC-SHAPE-35). Question: does a program other than the producer rebuild the hashed bytes from the logical value? 1. Name the hashed value. 2. Yes: hash JCS bytes from an RFC 8785 library. 3. No, the bytes travel or are stored with the hash: hash them as stored. Passes: a lock file's declaration hash over JCS, verified in another language. Fails: `sha256(json.dumps(doc, sort_keys=True))` checked by a Go verifier.

## Examples

```python
# wrong (JDOC-SHAPE-01, 17, 23): bare array, escaped non-ASCII, indent and final newline left to chance
print(json.dumps(findings, indent=1), end="")
# right
sys.stdout.write(
    json.dumps({"schema_version": 1, "findings": findings}, ensure_ascii=False, indent=2) + "\n"
)
```

```jsonc
// wrong (JDOC-SHAPE-25, 27): legacy keys, retryable sent only when true, a null member
{"error": {"code": "not-found", "exit": 79, "message": "no package foo", "hint": null}}
// right
{"schema_version": 1, "command": "package show", "exit_code": 79, "error": {"kind": "not_found", "message": "no package foo", "retryable": false, "context": {"name": "foo"}}}
```

```jsonc
// wrong (JDOC-SHAPE-12): `package show foo` for an absent exact name, exit 0
{"schema_version": 1, "items": []}
// right: exit 79 with the not_found error document above; `package list 'foo*'` with no match stays exit 0 with "items": []
```

```python
# wrong (JDOC-SHAPE-30): argparse prints plain usage to stderr, stdout stays empty under --format json
parser = argparse.ArgumentParser()


# right: same exit 2, no `error()` override (PY-CLI-05), the error document on stdout
buf = io.StringIO()
try:
    with contextlib.redirect_stderr(buf):
        args = parser.parse_args()
except SystemExit as e:
    sys.stderr.write(buf.getvalue())
    if e.code == 2 and json_mode(sys.argv):
        emit_error(kind="usage_error", message=buf.getvalue().strip().splitlines()[-1], exit_code=2)
    raise
```

## What agents get wrong here

Ranked by how often they bite.

1. **Shortest-code emission.** `json.dumps(findings)` gives a bare array and escaped non-ASCII, `indent=1` and a missing newline drift, and a new script invents its own location key. JDOC-SHAPE-01, 17, 23.
2. **Cross-tool convention copy.** The agent adds a skip attribute to a `null` tool or `null` to an `omit` tool, writes `error.code` or a kebab `kind`, or tags stream records `event` because a sibling did. JDOC-SHAPE-05, 06, 26, 22.
3. **Presence and type as meaning.** `if retryable { insert }`, `false` omitted, `"false"` as a string, `""` or `0` for "none"; when calling, `.x == null` tested on an absent key. JDOC-SHAPE-09, 27, 10.
4. **Graceful emptiness.** `tags: []` for a missing name, a warning on stderr only, 0 bytes for no matches; when calling, `items: []` read as "does not exist". JDOC-SHAPE-01, 08, 12, 13.
5. **Second-run and pty blindness.** Output from an unsorted `glob`, `set` or `HashMap`, a timestamp or absolute path added "for debugging", a key order that changes on a pty. JDOC-SHAPE-18, 20, 23.
6. **Training-data shape import.** RFC 9457 on CLI stdout, `{"error": "msg"}`, prose in `detail`, `has_more` or `nextToken` with several end signals at once. JDOC-SHAPE-25, 26, 15.
7. **Mode confusion when calling.** Looping until a page is empty, accepting a stream with no `end`, or assuming that every non-zero exit carries an error document. JDOC-SHAPE-15, 22, 29.
8. **"Looks canonical" hashing.** `json.dumps(sort_keys=True)` as a canonical form, or a digest over the pretty stdout bytes. JDOC-SHAPE-35.
