---
title: JSON key, enum and scalar encoding
summary: JDOC-NAME rows for key and enum case, the union discriminator, boolean and quantity names, instants, durations, safe integers, non-finite numbers, digests, path classes, duplicate keys and one type per key, with the schema lint, sample lint and portable greps that prove them
---

# JSON key, enum and scalar encoding

Owns how keys, enum values and scalar values are spelled inside JSON that a tool emits or reads: reports, error documents, JSON Lines records, lock and state files, manifests. Rows JDOC-NAME-01 to 31; 03, 04, 07, 24, 28 and 29 are retired; 05, 30 and 32 are not shipped and stay reserved; 08 is an untabled schema-lint finding (array key ending `_list` or `_array`). Which word names which concept (`identifier`, `digest`, `kind`) is `family-vocabulary.md`'s. Null versus absent, key order, the error envelope and volatile fields are `document-shape.md`'s. Unknown enum values, renames and what counts as breaking are `versioning.md`'s. Flag-side durations, instant flags and choice spelling are `value-grammar.md`'s (ARGS-VAL-17, 18, 33). Config-key case is `flag-env-config.md`'s, schema dialect and closure are `json-schema.md`'s, and the scripts and their input files are `checks.md`'s (all siblings in this skill). UX-AGENT-07 allows `type`, `event` or `reason` as a stream discriminator; JDOC-NAME-06 narrows it to `type` for family tools. The error class slugs of UX-AGENT-09 follow JDOC-NAME-01.

Scope: every row binds family tools, the ones `vocabulary.toml` lists under `[[tool]]`. A foreign tool's hits print as `info:` notes, never findings. A document whose format a third-party spec defines (SARIF, SPDX, CycloneDX, OCI, `package.json`, an upstream object model the tool mirrors) is exempt as a whole through one `[json].mirrors` entry, never key by key.

Contents: [Dates and versions](#dates-and-versions) · [Variables and commands](#variables-and-commands) · [Schema lint](#schema-lint) · [Sample lint](#sample-lint) · [Registry and source probes](#registry-and-source-probes) · [Reading heuristics](#reading-heuristics) · [Judgment tests](#judgment-tests) · [Wrong and right](#wrong-and-right) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

| Fact | Source | Date | Re-check |
|---|---|---|---|
| Plain `JSON.parse` in Node v26.13.1 reads `9007199254740993` as `9007199254740992`. TC39 JSON.parse source-text access (stage 4) ships in that release and helps only a reader that opts in through a reviver | measured; [tc39/proposal-json-parse-with-source](https://github.com/tc39/proposal-json-parse-with-source) | 2026-12-11 | each Node major |
| jq 1.6 rounds an integer above 2^53 even on `jq .`; jq 1.7 passes the literal through and rounds only on arithmetic | measured | 2026-12-11 | each jq release. Pin one jq version in CI |
| Duplicate keys: DuckDB `json_extract` reads the first; Python, Node, jq and `serde_json` read the last (measured on five parsers). Go `encoding/json/v2` rejects them by default; the v1 API's behaviour under Go 1.27 is unmeasured | measured; [Go 1.27 release notes](https://go.dev/doc/go1.27) for v2 | 2026-12-11 | gap: run on Go before citing v1 |
| Python `json` defaults to `allow_nan=True` and writes `NaN`; `serde_json` 1.x writes `null` for a non-finite `f64`; `JSON.stringify(Infinity)` is `null` | [Python json docs](https://docs.python.org/3/library/json.html); serde_json source; measured | 2026-12-11 | each Python minor and serde_json minor |
| Held-out emitters behind the rationale cells: docker 29.10.0, cargo 1.100.1, pip 26.3, npm 11.20.0, ruff 0.17.5, gh 2.105.0, bandit 1.9.4 | captured output, 54 documents | 2026-12-11 | 12 months: re-run the sample lint on current releases |
| RFC 8259, RFC 7493 I-JSON (2^53 bound, duplicate names MUST NOT), RFC 3339, RFC 9557 (2024, `[zone]` suffix), RFC 6901 | rfc-editor.org | stable | on a new RFC only |
| AIP-140, 141 and 144; Zalando RESTful guidelines; Kubernetes API conventions; Azure guidelines vNext (camel case, the counter-position) | living web pages, undated | read 2026-12-11 | 12 months |
| Large-integer behaviour of Go `encoding/json` v2, Java Jackson and .NET `System.Text.Json` | documentation only, never run | 2026-12-11 | gap: run before citing |

**Pinned defaults**, each overridable once by an adopter: snake_case keys and enum values; discriminator `type`; whole-second instants (`[json].timestamp_digits = 0`); `_at` and `_date` suffixes, not AIP-140 `_time`; duration suffixes `_ms`, `_seconds`, `_days`; size suffix `_bytes`, not `size`. Record the choice in `vocabulary.toml` `[json]`, and where a check still enforces the default, add one `[[pin]]` row to `exemptions.toml` naming the rule and its decision record. JDOC-NAME-17, 20 and 27 are not exemptible.

## Variables and commands

`BIN` is the binary under test. `CHECKS` is the `checks/` directory of this skill; `vocabulary.toml`, `contract.toml`, `cases.toml` and `exemptions.toml` sit where your repository keeps them (formats in `checks.md`).

```sh
CHECKS=.claude/skills/cli-json-reference/checks
# Schema lint: every schema the contract lists
python3 -I "$CHECKS"/schema_lint.py --contract contract.toml --vocabulary vocabulary.toml --exemptions exemptions.toml
# Sample lint, cases mode: runs the binary once per case and lints what it prints
python3 -I "$CHECKS"/json_sample_lint.py --cases cases.toml --vocabulary vocabulary.toml --exemptions exemptions.toml -- "$BIN"
# Sample lint, file mode: a committed document such as a lockfile or state file
python3 -I "$CHECKS"/json_sample_lint.py --tool mytool --vocabulary vocabulary.toml --exemptions exemptions.toml mytool.lock.json
# Registry shape
python3 -I "$CHECKS"/surface_lint.py --vocabulary vocabulary.toml
```

Exit 0 is the pass, 1 means findings, 2 means a usage error or a broken input file. `--must-only` exits 1 on MUST findings only. A `did not run:` line is a missing input, never a pass. The sample lint decides no key case: case is decided on schemas, because 100% of schema-less key-case hits on one measured CLI were map keys. `schema_lint.py` also flags an array key ending `_list` or `_array`, an untabled finding whose message carries the fix: rename it to a plural noun.

## Schema lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-NAME-01 | Spell every object key, string enum value, `const` value and discriminator value in snake_case matching `^[a-z][a-z0-9]*(_[a-z][a-z0-9]*)*$`, and give every serialised Rust enum `#[serde(rename_all = "snake_case")]`, never `Debug` or `Display` text in a string field. **Pinned** (snake). An enum or `const` set whose values copy an external naming verbatim (theme names, locale tags, MIME types) keeps that spelling: record one `[[exemption]]` at the pointer the schema lint prints for the set, which covers every value in it. | Agents copy `createdAt` or `not-found` from the last tool they read, and `== "not-found"` silently misses `not_found`. One measured CLI emitted `"Zsh"` through a missing rename; its sibling shipped 10 kebab-case enums. | Schema lint: no JDOC-NAME-01 line. Source half: see block JDOC-NAME-01. | MUST |
| JDOC-NAME-06 | Tag every union in an emitted document, and every JSON Lines record, with a string discriminator named `type` on every arm, and never emit a shape-inferred (`#[serde(untagged)]`) output type. **Pinned** (`type`). A binary slot whose arms are exactly `{"text": ...}` and `{"bytes": ...}` is exempt through one `[[exemption]]` for JDOC-NAME-06 at the slot's pointer. | Shape sniffing picks the first arm that parses, so a new arm reorders an agent's guesses. Held-out 2026-12-11: cargo tags with `reason`, gh with `__typename`, and ruff and docker JSON Lines carry no tag. | Schema lint: no JDOC-NAME-06 line (it also fails arms that discriminate on `kind`). Source: see block JDOC-NAME-06. | MUST |
| JDOC-NAME-10 | Name boolean keys as bare predicates (`default`, `locked`, `signed`) with no `is_`, `has_`, `can_` or `should_` prefix, use `no_*` only to mirror a `--no-*` flag of the same tool, and emit only the literals `true` and `false`. | Mixed `is_default`, `default` and `config_exists` styles defeat prediction, `no_verify: false` is a double negative, and the string `"false"` is truthy in jq, JavaScript and Python. | Schema lint: no JDOC-NAME-10 line (`no_*` stems are matched against `[[flag]]` names and `orphans_allow`). | SHOULD |
| JDOC-NAME-13 | End instant keys in `_at` (`format: date-time`) and calendar-day keys in `_date` (`format: date`, `YYYY-MM-DD`), and never use a bare `created`, `updated`, `time`, `timestamp` or `date` key. **Pinned** (`_at`). | The suffix tells the agent which shape to parse. One measured index carried a date-only bare `created` in 152 of 152 files, which cannot be ordered across zones. | Schema lint: no JDOC-NAME-13 line. | SHOULD |
| JDOC-NAME-14 | Back every timestamp field with the family's one timestamp type, which truncates to the family precision when it is built and appears in the schema as a `$ref` to one `Timestamp` definition. | Ad hoc `now()` formatting into a plain string field leaked 9 fraction digits into 2 fields of one measured CLI whose timestamp type promised whole seconds. | Schema lint: no JDOC-NAME-14 line (one `format: date-time` node per schema file, every other instant `$ref`s it). | SHOULD |
| JDOC-NAME-16 | End every quantity key with its unit (`_bytes`, `_ms`, `_seconds`, `_days`, `_count`, `_bp`, `_ppm`, `_percent`), name counts `_count` and never `num_*`, and never emit a quantity, ratio or age as a display string. **Pinned** (`_bytes`). | `written_size` and gh's `diskUsage` (in KB) make the reader guess the unit. docker 29.10.0 emits `"12.8MB"`, `"0.00%"` and `"37 minutes ago"`, which sort as strings and change between two runs with no input change. | Schema lint: no JDOC-NAME-16 line (bare numbers only in `[json].unitless_keys`; a `role = "config"` schema is skipped, its keys follow SEAM-03; keys ending `_version`, `_id`, `_number` or `_index`, and `pid`, are not quantities). Display strings: see block JDOC-NAME-16. | SHOULD |
| JDOC-NAME-18 | Give every schema integer node, nullable ones included, a `maximum` or `exclusiveMaximum` of at most 9007199254740991 and a `minimum` of at least -9007199254740991, unless it has a `const`, an `enum` or a `format` of 32 bits or narrower. | Readers learn the bound from the schema, and OpenAPI `int64` promises a JavaScript reader nothing. 12 of 18 foreign schemas and 45 nodes of one measured report schema were unbounded. | Schema lint: no JDOC-NAME-18 line. | SHOULD |
| JDOC-NAME-23 | Type every reference-shaped field (digest, package reference, version) as a `$ref` to the one shared `$defs` entry that carries its `pattern`, and use the same definition in every document of the family. | A bare `{"type": "string"}` gives an agent nothing to validate against. One measured CLI typed `package` in 4 of 14 places; its sibling used 4 digest spellings. | Schema lint: no JDOC-NAME-23 line (reads `[[term]].type_ref`; flags one key mapped to two `$ref` targets across the contract). | SHOULD |

```sh
# JDOC-NAME-01: serde case other than snake_case, and Debug text formatted into a field. A `lowercase` hit passes only when every variant is one word.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' \
  | xargs -0 -r grep -H -n -E -e 'rename_all[[:space:]]*=[[:space:]]*"(lowercase|UPPERCASE|kebab-case|camelCase|PascalCase|SCREAMING_SNAKE_CASE|SCREAMING-KEBAB-CASE)"' -e 'format!\("[{]:[?][}]"' --
# JDOC-NAME-06: any hit on a serialised output type is the finding; ledger input-only types
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' \
  | xargs -0 -r grep -H -n -E -e '#\[serde\([^]]*untagged' --
# JDOC-NAME-16: display strings for quantities in committed JSON. Point the same grep at a captured output file too.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.json' \
  | xargs -0 -r grep -H -n -E -e ':[[:space:]]*"-?[0-9]+(\.[0-9]+)?[[:space:]]?([kKMGTP]i?B|B|%)"' -e ' ago"' --
```

## Sample lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-NAME-12 | Emit every instant as RFC 3339 UTC `YYYY-MM-DDTHH:MM:SSZ`, with a fraction of exactly 3, 6 or 9 digits only where the family opts in, and never an offset other than `Z` (`+00:00` included), a lowercase `t` or `z`, an RFC 9557 `[...]` suffix, a space separator, a zone abbreviation or a C-locale date. **Pinned** (whole seconds). | `+01:00` spells one instant differently per author zone and breaks string sort: 118 of 118 metadata files in one measured catalog. docker 29.10.0 prints `2026-12-07 20:36:22 +0100 CET`, which changes under another `TZ` and which `datetime.fromisoformat` rejects. | Sample lint: no JDOC-NAME-12 line (fraction length checked against `[json].timestamp_digits`). Committed JSON: see block JDOC-NAME-12. | MUST |
| JDOC-NAME-15 | Emit every duration as a non-negative integer under a key ending `_ms`, `_seconds` or `_days`, never as `"30s"`, `"PT30S"`, a float, a `{secs, nanos}` object or a unitless number. **Pinned** (three suffixes). | An agent cannot tell seconds from milliseconds, and each string form needs its own parser (Go, protobuf, ISO 8601). One measured CLI's config held unitless `timeout` and `timeout_sec` integers. | Sample and schema lint: no JDOC-NAME-15 line (`_ms` keys and `format: duration`). A duration word with no unit: see block JDOC-NAME-15. | MUST |
| JDOC-NAME-17 | Never emit a JSON number whose absolute value exceeds 9007199254740991, and emit a value from a 64-bit domain (hash- or random-derived id, inode or file index, nanosecond epoch) as a decimal string matching `^(0\|[1-9][0-9]*)$`. | Node v26.13.1 `JSON.parse` and jq 1.6 round such a value, while Rust and Python never warn, so the loss is silent and one-way. A 2026 epoch in nanoseconds is already 1.797e18. | Sample lint: no JDOC-NAME-17 line (judged on the source token). Source: see block JDOC-NAME-17. | MUST |
| JDOC-NAME-20 | Never emit `NaN`, `Infinity` or `-Infinity`: pass `allow_nan=False` to every Python `json.dump` and `json.dumps`, and hold no raw `f32` or `f64` in a Rust output struct. | Python's default writes non-JSON `NaN` and re-emits `1e400` as `Infinity`; `serde_json` turns a non-finite float into an invisible `null`. 0 of 34 `json.dump` call sites in 20 measured check scripts passed `allow_nan`. | Sample lint: no JDOC-NAME-20 line. Source: see block JDOC-NAME-20. | MUST |
| JDOC-NAME-21 | Keep fractional and exponent numbers out of emitted documents by writing a ratio as an integer in a smaller unit (`_ms`, `_bp`, `_ppm`) and money, or any decimal of more than 15 significant digits, as a string with a stated scale. | Floats do not round-trip across languages and make diffs noisy. A 17-digit decimal is cut to a double by Node, jq 1.6, default `serde_json` and DuckDB. | Sample lint: no JDOC-NAME-21 line (allowed pointers go in `[json].float_paths`). | SHOULD |
| JDOC-NAME-22 | Spell every digest as one lowercase string matching `^(sha256:[0-9a-f]{64}\|sha384:[0-9a-f]{96}\|sha512:[0-9a-f]{128})$`, never bare hex, uppercase, `sha256=`, SRI `sha512-` base64 or an `{algorithm, hex}` object. | An algorithm-less hash is ambiguous, and several spellings of one fact make agents compare the wrong strings. Held-out: pip 26.3 `sha256=`, npm 11.20.0 bare 40-hex `shasum` and `sha512-` integrity. | Sample lint: no JDOC-NAME-22 line (keys ending `digest`). Other digest-like keys: see block JDOC-NAME-22. | MUST |
| JDOC-NAME-25 | Declare every path-valued property machine-local (absolute, native separator, stated in the schema description or the document's registry entry) or portable (relative to a stated base, `/`-separated, no leading `/`, drive letter, `\` or `..` segment), and end path keys in `_path` or `_dir`. | An agent copies an absolute path from a local report into a committed file, which then breaks on every other machine. "Never absolute" and "always absolute" each failed respected tools on the same fields. | Sample lint: no JDOC-NAME-25 line for pointers in `[json].portable_paths`. Read: portability test, "can another machine, a CI runner or a cache read this document?" | SHOULD |
| JDOC-NAME-27 | Emit each key at most once per object, compared after escape processing, and never the token `-0` or `-0.0`. | A validator and a consumer read different values: DuckDB takes the first duplicate, five other parsers the last, and Go's `encoding/json/v2` rejects it. `-0` keeps its sign in some parsers only. | Sample lint: no JDOC-NAME-27 line. | MUST (duplicates), SHOULD (`-0`) |
| JDOC-NAME-31 | Give each key one JSON type and one value grammar in every document of the tool: a boolean is `true` or `false`, a count is an integer, and a reference matches its one `$defs` pattern with no shorthand that depends on the working directory. | `jq 'select(.IPv4)'` selects every docker network because `"false"` is truthy. docker's `Containers` is an integer in `info` and a string in `images`. cargo 1.100.1 drops `name@` from a package `id` when the directory matches the package name. | Sample lint over every case of the tool in one run: no JDOC-NAME-31 line. Scalars that are always strings: see block JDOC-NAME-31. | MUST |

A hand-authored input file takes the ARGS-VAL-18 string grammar for durations, and a unitless integer is accepted nowhere. A document that lists settings by name (`{"key": "timeout", "value": "30s"}`) carries the setting name as a value, so JDOC-NAME-15 does not apply to it. Under JDOC-NAME-17, a consumer-side reviver, `UseNumber` or `arbitrary_precision` never replaces the bound; wrap a bounded 64-bit producer type in a serialiser that raises above 2^53-1. A machine-local path field is a declared volatile field (`document-shape.md`), and a field that echoes a caller-supplied path keeps the caller's form. A protocol-fixed digest field (SRI `integrity`, a registry `shasum`) gets one `[[exemption]]` row per pointer naming the spec.

```sh
# JDOC-NAME-12: an offset, a [zone] suffix, or a lowercase z in committed JSON. Any hit is the finding.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.json' ':(exclude,glob)**/fixtures/invalid/**' \
  | xargs -0 -r grep -H -n -E -e '"[0-9]{4}-[0-9]{2}-[0-9]{2}T[^"]*([+-][0-9]{2}:[0-9]{2}|\[[^"]+\])"' -e '"[0-9]{4}-[0-9]{2}-[0-9]{2}[tT][0-9:.]+z"' --
# JDOC-NAME-15: emitted documents only (narrow the pathspec to captured output and lock or state files; exclude `*.schema.json` and hand-authored config). A hit is the finding unless the file is hand-authored input, which keeps the ARGS-VAL-18 string.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.json' \
  | xargs -0 -r grep -H -n -E -e '"([a-z0-9]+_)*(timeout|ttl|duration|elapsed|delay|interval|latency|uptime|lifetime|retry_after|expires_in)"[[:space:]]*:' --
# JDOC-NAME-17, 20: raw 64-bit integers and floats in serialised Rust structs. Narrow the pathspec to output, state and config modules; each hit needs a bounded wrapper, a string, or a ledger row.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' \
  | xargs -0 -r grep -H -n -E -e '^[[:space:]]*(pub(\([a-z]+\))?[[:space:]]+)?[[:alnum:]_]+:[[:space:]]*(Option<|Vec<)?(u64|i64|u128|i128|f32|f64)([^[:alnum:]_]|$)' --
# JDOC-NAME-20: Python emitters without allow_nan=False. A call split across lines shows up too; read it.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | xargs -0 -r grep -H -n -E -e 'json\.dumps?\(' -- \
  | grep -v -F -e 'allow_nan=False'
# JDOC-NAME-22: digest-like keys whose value is not prefixed sha256:, sha384: or sha512:. Bare `sha` (a git object id) is not a digest key. Reads one key per line (pretty-printed JSON).
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.json' \
  | xargs -0 -r grep -H -n -E -e '"([a-z0-9]+_)*(hash|checksum|shasum|sha[0-9]+|integrity)"[[:space:]]*:[[:space:]]*"' -- \
  | grep -v -E -e ':[[:space:]]*"sha(256|384|512):[0-9a-f]+"'
# JDOC-NAME-31: scalars carried as strings. Read each hit: a count, flag or measurement is the finding; an id, version or name is not.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.json' \
  | xargs -0 -r grep -H -n -E -e ':[[:space:]]*"(true|false|N/A|--|-?[0-9]+)"' --
```

## Registry and source probes

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-NAME-02 | Declare the family's key case, enum case, discriminator, data-map pointers and mirror documents in `vocabulary.toml` `[json]`, list every per-key deviation in `exemptions.toml` with rule, RFC 6901 pointer, reason and decision record, and never emit two spellings of one key. | An undeclared deviation is unpredictable and a stale exemption hides a regression. Two spellings (`schemaVersion` beside `schema_version`; npm `init-author-email` beside `init.author.email`) double an agent's grep surface. | `surface_lint.py --vocabulary vocabulary.toml`: no JDOC-NAME-02 line; any lint run with `--exemptions`: no FAM-GATE-05 (stale entry) line. Read: lowercase each object's keys and drop `_`, `-` and `.`; do two keys collide? | SHOULD |
| JDOC-NAME-26 | When a path is not valid UTF-8, fail with a typed error that names the item, or in a Python check script render it with `os.fsdecode(p).encode("utf-8", "backslashreplace").decode("utf-8")`, and never serialise `to_string_lossy` output, U+FFFD or a lone surrogate. | A lossy mapping makes two files look like one: ruff 0.17.5 renders `\xff.py` as `�.py`. One measured check script emitted a lone surrogate, which strict I-JSON readers reject. | See block JDOC-NAME-26: the probe greps print nothing (a valid surrogate pair is read, not counted), and each `to_string_lossy` hit beside a serialised field is read. | SHOULD |

```sh
# JDOC-NAME-26: probe on Linux (APFS refuses the name). `scan` stands for the CLI's own command that walks a directory.
mkdir -p probe && python3 -I -c "open(b'probe/bad\xff.md', 'wb').write(b'x')"
"$BIN" --format json scan probe >out.json; echo "exit $?"
grep -n -F -e '�' -- out.json
# a JSON escape of a surrogate; a valid pair from an astral character also matches, read it
grep -n -i -E -e '(^|[^\\])(\\\\)*\\ud[89a-f][0-9a-f]{2}' -- out.json
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -F -e 'to_string_lossy' --
```

## Reading heuristics

No script decides these rows. A review reports each as `unverified: reading heuristic` and never counts it toward a pass rate.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-NAME-09 | Model a collection by who chooses its keys: a runtime-keyed object map (`propertyNames`) that holds data entries only, an array of objects with `name` when a key can contain `/`, `.`, `@` or `~`, and a fixed record when the schema author chooses the keys. | Keys such as `ghcr.io/org/repo` or `@types/node` turn into `~1`-escaped pointers. bandit 1.9.4 puts `_totals` beside the file names in `metrics`, so `length` is off by one and a file named `_totals` collides. | Read: dictionary-or-record test. Who chooses the key strings at runtime, and can one contain `/ . @ ~`? | SHOULD |
| JDOC-NAME-11 | Apply the third-state test before publishing a boolean, and ship a string enum with an explicit `unknown` or `not_applicable` value when any answer is yes. | A boolean with a hidden third state ships as `null`, which agents read as `false`. One measured CLI emitted `update_available` and `viewer_up` as `null` from `Option<bool>`. | Read: third-state test. Can the value be unknown or not applicable, or need a third option within 2 releases? | SHOULD |
| JDOC-NAME-19 | Emit a digits-only value as an opaque string unless a caller adds, subtracts, averages, converts or orders it by magnitude, and keep it a number only when the upstream protocol fixes it as one and JDOC-NAME-18 states its bound. | Numeric ids invite arithmetic and precision loss: Kubernetes carries int64 as strings, and the X API added `id_str` for the 53-bit JavaScript limit. A bounded counter such as a transparency-log index stays a number. | Read: identifier test. What does a caller do with this value besides print it or look it up? | SHOULD |

## Judgment tests

**Dictionary-or-record test** (JDOC-NAME-09). Question: who chooses the key strings of this object? (1) If the schema author fixes them, use a record. (2) If data or users choose them, check whether a key can contain `/`, `.`, `@` or `~`; if yes, use an array of objects with `name`, if no, an object map with `propertyNames`. (3) Put any total or summary in a sibling key, never inside the map. Passes: `{"platforms": {"linux_amd64": {...}}, "platform_count": 2}`. Fails: `{"packages": {"ghcr.io/org/repo": {...}, "_totals": {...}}}`.

**Third-state test** (JDOC-NAME-11). Question: does `false` carry exactly one meaning, forever? (1) Ask whether the value can be unknown or not applicable (offline, not computed, no such thing). (2) Ask whether `false` means two things, or `true` needs a qualifier. (3) Ask whether a third option is plausible within 2 releases. Any yes ships an enum. Passes: `"update": "available" | "none" | "unknown"` for an update check that can run offline. Fails: `"update_available": null` when the registry was unreachable.

**Identifier test** (JDOC-NAME-19). Question: what does a caller do with this value besides print it or look it up? (1) List the operations: arithmetic, averaging, unit conversion, ordering by magnitude. (2) None applies: emit a string. (3) One applies: keep a number only if the upstream protocol fixes it and the schema bound is at most 2^53-1. Passes: `"owner_id": "583231"` for a forge user id. Fails: `"inode": 18446744073709551615`.

**Portability test** (JDOC-NAME-25). Question: can another machine, a CI runner or a cache read this document? (1) Yes: the class is portable, so every path is relative to a stated base with `/`, and the pointer goes in `[json].portable_paths`. (2) No: the class is machine-local, so paths are absolute and the schema description says so. (3) A report that echoes a caller's path keeps the caller's form. Passes: a lockfile with `"source_path": "src/lib.rs"`. Fails: a lockfile with `"source_path": "C:\\Users\\me\\proj\\src\\lib.rs"`.

## Wrong and right

serde defaults leak variant names and untagged unions (JDOC-NAME-01, 06):

```rust
#[derive(Serialize)]
#[serde(untagged)]
enum Event { Started { at: Timestamp }, Done { ok: bool } }
#[derive(Serialize)]
enum Shell { Zsh, Bash } // emits "Zsh"
```

```rust
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event { Started { started_at: Timestamp }, Done { ok: bool } }
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Shell { Zsh, Bash } // emits "zsh"
```

A Python emitter with the defaults, then the strict recipe (JDOC-NAME-20, 26):

```python
row = {"path": str(p)}  # lone surrogate for a non-UTF-8 name
json.dump(report, sys.stdout)  # writes NaN for float("nan")
sys.stdout.write("\n")
```

```python
row = {"path": os.fsdecode(p).encode("utf-8", "backslashreplace").decode("utf-8")}
json.dump(report, sys.stdout, ensure_ascii=False, allow_nan=False, indent=2)
sys.stdout.write("\n")
```

One document, every scalar wrong, then right (JDOC-NAME-01, 10, 12, 13, 15, 16, 17, 22):

```json
{"created": "2026-12-07 20:36:22 +0100 CET", "timeout": "30s", "size": "12.8MB", "isDefault": "false",
 "digest": "sha256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
 "inode": 18446744073709551615, "status": "not-found"}
```

```json
{"created_at": "2026-12-07T19:36:22Z", "timeout_ms": 30000, "size_bytes": 12800000, "default": false,
 "digest": "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
 "inode": "18446744073709551615", "status": "not_found"}
```

## What agents get wrong here

Ranked by measured drift, most frequent first.

1. **Cross-tool copy.** The agent imports the spelling of the last tool it read: `== "not-found"` against `not_found`, an `event` tag in a `type` family, `_size` beside `_bytes`, `createdAt` among snake keys (JDOC-NAME-01, 06, 16, 02).
2. **Format by example.** The first example in context fixes the shape: a date-only `created`, `+01:00` from the author's machine, 9-digit nanoseconds, `"30s"` durations, bare-hex or `sha256=` digests (JDOC-NAME-12, 13, 15, 22).
3. **Silent numeric loss.** Nothing in Rust or Python signals the JavaScript and jq limit: `u64` ids as numbers, `float('nan')` written as `NaN`, `null` for NaN from `serde_json`, `-0` losing its sign (JDOC-NAME-17, 18, 20, 27, 19).
4. **Language-default leak.** The framework's default serialisation goes out unread: no `rename_all` (`"Zsh"`), `lowercase` on a two-word variant (`notarmed`), `Option<bool>` as `null`, `to_string_lossy` on paths, `is_*` habits from Java and C# (JDOC-NAME-01, 10, 11, 26).
5. **Shape inference.** A convenient shape wins over a discriminated one: `#[serde(untagged)]` because it looks simpler, maps keyed by `ghcr.io/org/repo` (JDOC-NAME-06, 09).
6. **Type and grammar instability.** The agent stringifies to match a template or takes a shorter form when it is unambiguous: `"false"` and `"0"`, one key typed two ways across commands, an id shorthand that depends on the directory name, duplicate keys from splicing JSON as text (JDOC-NAME-31, 27).
7. **Machine-local leak.** The agent copies output across a machine boundary: an absolute path from a local report written into a committed file, Windows backslashes in a lockfile (JDOC-NAME-25).

As a caller: run `--format json` once and list the exact keys before scripting against them, and file a number above 9007199254740991 as a defect against the emitter instead of reaching for `arbitrary_precision`, `UseNumber` or a reviver.
