---
title: JSON versioning and reader strictness
summary: JDOC-EVO rows for the schema_version marker, which changes force a bump, how to retire a field, which readers reject unknown data and which tolerate it, open output enums, must-understand gates and lossless rewrites, with the sample lint, schema lint, schema diff and reader fixtures that prove them
---

# JSON versioning and reader strictness

Owns change over time inside JSON documents and the files a tool reads back: the shape-version marker, the bump rule and its classification table, field retirement, reader strictness per document class, open output enums, must-understand gates and lossless rewrites. Rows JDOC-EVO-01 to 31; 15 and 18 are pointers; 04, 10, 11, 12, 25, 26 and 27 are retired (see Not in this file), and the numbers stay reserved. Schema closure per class and the `$id` major are `json-schema.md`'s (JSCH-08, JSCH-03). Stream framing (`start` and `end` records), null versus absent and the error envelope are `document-shape.md`'s (JDOC-SHAPE-22). Key and enum spelling and duplicate-key emission are `naming-and-encoding.md`'s (JDOC-NAME-27). Closed flag values are `value-grammar.md`'s (ARGS-VAL-17), closed env and config values `flag-env-config.md`'s (SEAM-05), command-line renames `surface-evolution.md`'s (ARGS-EVO), and the scripts, `contract.toml`, `ledger.toml` and the duplicate-rejecting loader are `checks.md`'s (FAM-GATE-07), all siblings in this skill. Shipped rows cited, never restated: UX-AGENT-04 (an integer `schema_version` in every document, bumped on a break), UX-AGENT-05 (consumers of tool JSON ignore unknown fields), UX-AGENT-07 (streams end with a terminal event), and DATA-FMT-01 to 04 for Rust on-disk formats.

Scope: every row binds family tools, the ones `vocabulary.toml` lists under `[[tool]]`. A foreign tool's hits print as `info:` notes. A document whose format a third-party spec defines (SARIF, SPDX, CycloneDX, OCI, `package.json`) is exempt as a whole through one `[json].mirrors` entry or a `borrowed` key in `contract.toml`, never key by key.

Contents: [Dates and versions](#dates-and-versions) · [Variables and commands](#variables-and-commands) · [Document classes](#document-classes) · [Marker and schema lint](#marker-and-schema-lint) · [Schema diff against the last release](#schema-diff-against-the-last-release) · [What is breaking](#what-is-breaking) · [Reader fixtures](#reader-fixtures) · [Reading heuristics](#reading-heuristics) · [Judgment tests](#judgment-tests) · [Wrong and right](#wrong-and-right) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

| Fact | Source | Date | Re-check |
|---|---|---|---|
| uv 0.13.9 refuses `version = 99` in `uv.lock` with "unsupported schema version (v99, but only v1 is supported)" plus two remedies, and accepts and keeps `revision = 99` | measured; uv `crates/uv-lock/src/lock/mod.rs` | 2026-12-11 | each uv minor |
| cargo 1.100.1 refuses `Cargo.lock` `version = 99`, reads an unknown `[zz_future]` table without error, and drops it when `cargo add` rewrites the lock. cargo's JSON messages changed what `package_id` holds in 1.77, with no version field to carry it | measured; cargo external-tools reference | 2026-12-11 | each cargo minor |
| npm 11.20.0 loads a `package-lock.json` with `lockfileVersion: 99`, installs, and keeps writing 99 | measured; npm v11 package-lock docs | 2026-12-11 | each npm major |
| git 2.43.0: `extensions.zzfuture=true` is fatal under `core.repositoryformatversion=1` and ignored under 0 | measured; git-scm repository-version | 2026-12-11 | 24 months |
| Claude Code 2.1.345 stream-json: feature detection through a `capabilities` array, "ignore values you don't recognize" | headless docs plus a run | 2026-12-11 | 6 months |
| Terraform 1.1 and later: JSON `format_version` is a `"1.0"` string; consumers ignore unknown properties and reject an unsupported major. pip installation report `version` 1 is stable since pip 23.0, and "tools must check" it | developer.hashicorp.com; pip docs | read 2026-12-11 | 12 months |
| Held-out foreign schemas: 75 `deprecated: true` nodes in 7 schemas use 4 prefix spellings, and 20 more nodes say "deprecated" only in prose. pip 26.3 emits `archive_info.hash` beside `archive_info.hashes.sha256` with no deprecation mark | captured | 2026-12-11 | 12 months |
| RFC 9413 (2023: tolerance only as a declared extension rule), RFC 7493 I-JSON, RFC 8259 section 4, RFC 7515 `crit`, the TUF spec (preserve and hash unknown data), AIP-180, protobuf "never reuse a tag", the Kubernetes deprecation policy | rfc-editor.org and living pages | read 2026-12-11 | RFCs on a new RFC only; pages 12 months |

**Pinned defaults**, each overridable once by an adopter: `schema_version` first among the keys (JDOC-EVO-01, overridden by `key_order = "sorted"` in `vocabulary.toml`); new roots start at 1 (JDOC-EVO-09); the gate list is spelled `requires` (JDOC-EVO-29). A grandfathered marker spelling (`lock_version`, `format_version`) stays as it is, because a rename is itself a break. Lint that file in its own `json_sample_lint.py` run whose `--exemptions` file holds one `[[exemption]]` for JDOC-EVO-01 at pointer `""`, and never pass that file to any other run; never a `[[pin]]`, which silences the marker check for every document of the tool. The marker name and integer type stay MUST for every new document.

## Variables and commands

`BIN` is the binary under test. `CHECKS` is the `checks/` directory of this skill; `vocabulary.toml`, `contract.toml`, `cases.toml`, `ledger.toml`, `exemptions.toml` and the `baseline/` directory sit where your repository keeps them (formats in `checks.md`).

```sh
CHECKS=.claude/skills/cli-json-reference/checks
python3 -I "$CHECKS"/json_sample_lint.py --cases cases.toml --vocabulary vocabulary.toml --exemptions exemptions.toml -- "$BIN"  # sample lint, one run per case (JDOC-EVO-01, 29)
python3 -I "$CHECKS"/json_sample_lint.py --tool mytool --vocabulary vocabulary.toml --exemptions exemptions.toml mytool.lock.json  # a committed lock or state file
python3 -I "$CHECKS"/schema_lint.py --contract contract.toml --vocabulary vocabulary.toml --exemptions exemptions.toml  # JDOC-EVO-02, 08, 28
python3 -I "$CHECKS"/schema_diff.py --contract contract.toml --baseline baseline --ledger ledger.toml  # JDOC-EVO-05, 07, 08, 09, 16, 29
```

File mode applies JDOC-EVO-01 to every file: pass only machine-written documents (class B, C, D), never a hand-written config. File mode reads JSON and JSON Lines only. A TOML lock or config is checked through its schema (`source_format = "toml"` in its `contract.toml` entry) and the block of its row, never passed to `json_sample_lint.py`.

Exit 0 is the pass, 1 means findings, 2 means a usage error or a broken input file. `--must-only` exits 1 on MUST findings only. A `did not run:` line is a missing input, never a pass. The baseline is the schema set of the last release tag, never `main`: a diff against `main` misses every break that landed since the release.

**Not in this file:** JDOC-EVO-04 (per-root version map on `version --format json`, multi-root tools only), 10 (migration period for a document that shipped unmarked: a ledger row, nothing to compute), 11 (an output pin flag, deferred until a tool emits two shapes), 12 (stability statement) and 27 (joinable streams, no captured stream to probe) did not pass the selection bar. 15 is JSCH-08 in `json-schema.md`, 18 is ARGS-VAL-17 and SEAM-05. Each number above is retired from the shipped tables and not reused. An unmarked legacy document is a migration exemption to UX-AGENT-04 for one recorded period, never a licence for a new unmarked document.

## Document classes

Strictness is a property of the document class, not of the language or the tool. Closure lives where the document is made; openness lives where an older or newer version consumes it. Enums follow direction: an enum the tool emits is open (JDOC-EVO-17), and an enum a human or caller supplies is closed (ARGS-VAL-17, SEAM-05).

| Class | Example | Writer and reader | Reader on an unknown member | `contract.toml` class | Rows |
|---|---|---|---|---|---|
| A | project config, one tool version reads it | a human writes, one version reads | reject, exit 78 (EX_CONFIG) | `input-strict` | 20, 21 |
| A' | user config, several tool versions read it | a human writes, many versions read | accept, warn once, strict lint fails | `input-fleet` | 22 |
| B | lock or state file the tool rewrites | the tool writes and rewrites, versions differ | refuse, or round-trip it | `lock` | 07, 23, 31 |
| C | `--format json` report | the tool writes, callers read | ignore (UX-AGENT-05) | `output` | 13, 17 |
| D | wire file many tool versions read (index, manifest) | one version writes, many read | ignore, unless gated | `wire`, `public-wire` | 14, 29, 30 |

## Marker and schema lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-EVO-01 | Name the shape-version marker `schema_version` and make it a JSON integer of 1 or more at the root of every machine-written document, first among the keys unless `vocabulary.toml` declares `key_order = "sorted"`. **Pinned** (position). | Agents copy the neighbour's key: 7 marker spellings across 30 measured schemas, 11 with none, a string `"1"` in one measured CLI's execution record, and Terraform's `"1.0"` string as the most visible precedent. A bare-array root cannot carry a marker at all. | Sample lint: no JDOC-EVO-01 line (a stream is checked on line 1). | MUST (name, type), SHOULD (position) |
| JDOC-EVO-02 | Pin the marker in the schema as `{"type": "integer", "const": N}`, never as `minimum`, `format: uint32` or a string. | A validator cannot refuse an unknown major from an unpinned schema. A generated Rust `u32` field yields `format: uint32, minimum: 0`, which one measured CLI's error schema shipped. | Schema lint: no JDOC-EVO-02 line. A `borrowed` or `llm-portable` contract entry is skipped. | SHOULD |
| JDOC-EVO-08 | Retire an output field by emitting it with `deprecated: true` and a description that opens `Deprecated:` and names the replacement until the next bump of its root, and never reuse a removed key or enum value. | 20 deprecated nodes in 7 held-out schemas said so only in prose, and pip 26.3 emits two digest keys for one value with neither marked, so a reader cannot tell which survives. Reuse feeds stale readers wrong data (protobuf: never reuse a tag). | Schema lint: no JDOC-EVO-08 line (marking, both directions). Schema diff: no JDOC-EVO-08 line (a key removed that the baseline did not mark deprecated). | SHOULD |
| JDOC-EVO-28 | Announce optional stream behaviour in a `capabilities` array of strings on the stream's `start` record, with no `enum` on its items, and keep `schema_version` for breaks only. | Comparing version strings for a feature breaks on every release. Claude Code 2.1.345 tells stream consumers to feature-detect through `capabilities` and to ignore unknown values. | Schema lint: no JDOC-EVO-28 line. Fixture `caps`: the consumer succeeds on the same branch. | SHOULD |
| JDOC-EVO-29 | Shape a must-understand gate as a `requires` array of snake_case feature names beside the marker, omitted when empty, bump the marker once when `requires` first appears, and check it right after the marker. **Pinned** (`requires`). | git 2.43.0 ignores an unknown extension under format version 0 and refuses it under 1: a gate that older readers never learned is no gate. JOSE `crit` forbids an empty list. A late check reports "unknown field" instead of "upgrade". | Sample lint: no JDOC-EVO-29 line. Schema diff: no JDOC-EVO-29 line (`requires` added without a bump). Fixture `gate`: exit 78, stderr names `zz_future` and `upgrade`. | SHOULD |

A borrowed standard keeps its own marker spelling (OCI `schemaVersion`), and an existing marker is never renamed in place. In Rust, the DATA-FMT-01 `version` struct field carries `#[serde(rename = "schema_version")]`, so the field name and the wire key stay separate. A hand-written document carries a marker only in class B. In a family stream the `start` record is the root. In a signed or hashed document, `requires` sits inside the protected content, and an unknown entry exits with the config-error exit (78, EX_CONFIG) and names every unknown entry.

## Schema diff against the last release

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-EVO-05 | Bump a root's marker by exactly 1 when the diff against the last release baseline shows a BREAKING change for that root or the ledger holds a `semantic` row for it, and never bump on an additive change. | Agents bump on every added field, or never bump after a rename. A one-way gate lets the ledger rot, so a ledger row that matches no change is red too. | Schema diff: no JDOC-EVO-05 line and no stale-ledger line. | MUST |
| JDOC-EVO-07 | In a class B file, bump the marker when an older reader would refuse or misread the new file, and treat an added member as additive only when the reader round-trips unknown members (JDOC-EVO-31). | A strict class B reader turns an added member into "unknown field" instead of "upgrade". uv 0.13.9 bumps `version` for breaks and moves only an informational `revision` for additions; cargo 1.100.1 tolerates an unknown table and then loses it, so tolerance without preservation does not count. | Schema diff with `class = "lock"`, `direction = "both"`: no JDOC-EVO-07 line. A tolerant, round-tripping reader that skips the bump records a `doc` ledger row and passes fixture `extra`. | SHOULD |
| JDOC-EVO-09 | Start every new root at 1, and start a legacy unmarked document that gains the marker at 1 unless the same release also breaks its shape. **Pinned.** | A gratuitous 2 breaks consumers that read a missing marker as 1, and adding the marker alone is additive. | Schema diff: no JDOC-EVO-09 line. | SHOULD |
| JDOC-EVO-16 | Treat a new value in an output enum or union tag as additive only when the baseline schema marked that enum `x-extensible-enum: true`, or `[json].enums_open` lists its pointer, and bump the marker otherwise. | Exhaustive readers crash on a value the contract never warned about. oasdiff classifies an unmarked response-enum addition as breaking, and RFC 9413 requires tolerance to be declared, not assumed. | Schema diff: no JDOC-EVO-16 line. | MUST |

A borrowed standard that bumps its marker on every addition and declares an extension slot (SARIF, CycloneDX) never meets an unannounced value, so its `borrowed` contract entry exempts it from JDOC-EVO-16. A schema generator upgrade that rewrites structure without changing instances takes a `doc` ledger row.

## What is breaking

`schema_diff.py` reads the column from the entry's `direction`; a class B file is declared `direction = "both"`, and an optional member added to its closed schema is BREAKING whatever `reader` says. A `both` entry takes the worse column.

| Change | Output (C, D) | Input, tolerant (A') | Input, strict (A) | Lock (B) |
|---|---|---|---|---|
| Add an optional member | additive | additive | additive | BREAKING (the schema is closed, JSCH-08) |
| Add a required member | additive | BREAKING | BREAKING | BREAKING |
| Add `requires` | BREAKING | BREAKING | BREAKING | BREAKING |
| Add an enum value or union tag | additive only if marked open in the baseline | additive | additive | BREAKING |
| Remove a member | BREAKING | additive | BREAKING | BREAKING |
| Rename, move between objects or arms, retype, narrow an integer, `null` to absent or back, remove an enum value | BREAKING | BREAKING | BREAKING | BREAKING |
| Widen a type (integer to number) | BREAKING | additive | additive | additive |
| Omit a key that was always present | BREAKING | n/a | n/a | n/a |
| Change the default of an input member | n/a | BREAKING | BREAKING | BREAKING |
| Tighten a constraint (`pattern`, `minimum`, `maxLength`) | additive | BREAKING | BREAKING | BREAKING |
| Change meaning, unit or identifier format at the same schema | BREAKING through a `semantic` row (JDOC-EVO-06) | same | same | same |
| Reword a description, meaning kept | `doc` ledger row, no bump | same | same | same |
| Add a root | additive, starts at 1 | | | |
| Remove a root | BREAKING, ledger row required (nothing left to bump) | | | |

## Reader fixtures

These rows run in the tool's own test suite. Plant each mutation into a copy of one real document of the class, commit it beside the tests, and assert the pass condition. For a TOML file, make the same edit by hand once. A diagnostic command that exits 0 and reports a broken file in a JSON field is checked through that field, declared in the test. A TOML parser that rejects a duplicate key itself passes JDOC-EVO-24.

| Fixture | Mutation | Rows |
|---|---|---|
| `marker` | `schema_version` set to the current value plus 1 | 13, 23 |
| `extra` | member `zz_future` added to every object | 14, 31, 07 |
| `enum` | every enum path from the schema set to `zz_future_value`; in a stream, one record's `type` set to `zz_future` | 17 |
| `typo` | the first key renamed to that key plus `x` (class A) | 20, 21 |
| `future` | `zz_future = 1` added at the top (class A') | 22 |
| `dup` | `{"a":1,"a":2}` at the root of an authored JSON input | 24 |
| `gate` | `requires: ["zz_future"]` at the current marker | 29 |
| `caps` | `zz_future` appended to `capabilities` on the `start` record | 28 |

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-EVO-13 | Make every consumer look up `schema_version` by name before any other key and refuse a value outside its supported set with an error that names the value, the supported set and an upgrade or downgrade step. | A renamed field becomes a silent null in an agent loop. npm 11.20.0 read `lockfileVersion: 99` and carried on; uv 0.13.9's refusal names `v99`, the supported `v1` and two remedies. | Fixture `marker`: the consumer exits non-zero, and stderr holds both numbers and `upgrade` or `downgrade`. | MUST |
| JDOC-EVO-14 | Make a class D reader ignore unknown members, with no `deny_unknown_fields`, `extra="forbid"`, `DisallowUnknownFields` or `JsonUnmappedMemberHandling.Disallow` on its types, unless the document carries a JDOC-EVO-29 gate. | The reader cannot know the writer's version, so strict reading bricks every older binary on the next additive release. UX-AGENT-05 already binds class C consumers. | Fixture `extra`: decode succeeds on the same branch as the unmutated document. Source: see block JDOC-EVO-14. | MUST |
| JDOC-EVO-17 | Decode an unknown output enum value, union tag or stream record `type` into an explicit unknown arm that keeps the raw string, and never crash on it or route it to a success branch. | `#[serde(other)]` drops the value, an exhaustive `match` or `if/elif/else: assert` crashes, and default-to-first-variant reports success. Terraform tells consumers to show `@message` for an unknown record type. | Fixture `enum`: the document decodes, the raw value is kept, success is not reported, and the stream consumer reaches its `end` record. | MUST |
| JDOC-EVO-20 | Make a class A reader reject an unknown member with the config-error exit (78, EX_CONFIG) and a message that names the key, the file and the line. | A typo in a hand-written config silently does nothing. 2 of 2 measured Rust CLIs exit 78 on a misspelled table. | Fixture `typo`: exit 78, and stderr holds the renamed key and a `:` followed by a line number. | MUST |
| JDOC-EVO-21 | Make the class A unknown-member error name the nearest valid key ("did you mean `clients`") when one lies within edit distance 2, and list the valid keys otherwise. | A 20-key dump makes people and agents guess the repair: 2 of 2 measured Rust CLIs and ruff 0.17.5 dump the full list. | Fixture `typo`: stderr matches `did you mean` followed by the original key. | SHOULD |
| JDOC-EVO-22 | Make a class A' reader accept an unknown member, warn once per key on stderr, and ship a strict lint command that fails on it. | Without the warning a typo is silent: one measured CLI exits 0 on `defualt` in its user config. cargo's `unused manifest key` warning is the precedent. | Fixture `future`: exit 0 and one stderr warning matching `unknown` and `zz_future`; the strict lint exits non-zero on the same file. | SHOULD |
| JDOC-EVO-23 | Make a class B reader probe the marker before parsing the rest and refuse a newer marker with the config-error exit (78, EX_CONFIG) and "written by TOOL VERSION; upgrade TOOL". | A version check placed after the field parse reports "unknown field" instead of "upgrade". DATA-FMT-02 and 03 state the same probe for Rust. | Fixture `marker` on the lock: exit 78, and stderr matches `newer` or `upgrade`. | SHOULD |
| JDOC-EVO-24 | Load every authored or untrusted JSON input, and every golden sample, through the duplicate-rejecting loader (`strict_loads`, FAM-GATE-07). | Python, Node, jq and serde_json keep the last duplicate and DuckDB the first, and a schema validator never sees duplicates. 26 measured check scripts called `json.load` with no duplicate check. | Fixture `dup`: non-zero exit with `duplicate` in stderr. Source: see block JDOC-EVO-24. | SHOULD |
| JDOC-EVO-31 | Make a reader that writes the document back either preserve unknown members or refuse them, never drop one silently, and always preserve them in a signed or hashed document. | cargo 1.100.1 dropped an unknown `[zz_future]` table from `Cargo.lock` on `cargo add` with no error. TUF requires unknown data to be preserved and hashed. | Fixture `extra`, loaded and saved with no semantic change: input and output are equal as parsed values, or the load exited non-zero. | SHOULD |

```sh
# JDOC-EVO-14: strict switches on reader types. A hit on a class C or D reader type is the finding, unless the type documents a JDOC-EVO-29 gate; class A and B readers are strict on purpose.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.go' ':(glob)**/*.cs' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -E -e 'deny_unknown_fields' -e "extra[[:space:]]*=[[:space:]]*['\"]forbid" -e 'Extra\.forbid' -e 'DisallowUnknownFields' -e 'JsonUnmappedMemberHandling\.Disallow' --
# JDOC-EVO-24: Python files that parse JSON and never use the duplicate-rejecting loader. A file that parses only the tool's own subprocess output (class C) passes.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | xargs -0 -r grep -l -E -e 'json\.loads?\(' -- \
  | tr '\n' '\0' | xargs -0 -r grep -L -F -e 'strict_loads' --
```

## Reading heuristics

No script decides these rows. A review reports each as `unverified: reading heuristic` and never counts it toward a pass rate.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JDOC-EVO-03 | Select a parser by `schema_version`, field presence or a `capabilities` entry, never by the tool's release number or `--version` text, and never write the release into the marker. | Version sniffing breaks on every release and misses real breaks. One measured CLI exposes only its release in its reports, so its consumers have no shape signal. | Read: version-sniffing test. Does this branch pick a shape by release instead of the marker, a field or a capability? | SHOULD |
| JDOC-EVO-06 | Record a change of meaning, unit, identifier format or enum-value meaning behind an unchanged key and type as a `semantic` ledger row, which forces the bump. | No differ sees it, and a consumer of the old version gets a wrong answer instead of an error: cargo changed what `package_id` holds in 1.77 with no version to carry it. | Read: same-key-same-meaning test on every changed `description`, `pattern`, serializer or formatter in the diff. | MUST |
| JDOC-EVO-19 | Classify every document the tool reads as A, A', B, C or D, and record the class and one skew sentence (who writes, who reads, how far apart their versions can be) on the reader type or in the spec. | Strictness picked per type by reflex, and a refactor removes a deliberate tolerance that has no stated reason. DATA-FMT-04 is the Rust mechanism of this decision. | Read: document-class test. Who rewrites it, can a newer writer reach an older reader, and who fixes a mistake? The `contract.toml` `class` matches the answer. | SHOULD |
| JDOC-EVO-30 | Add a must-understand gate only when skipping the member would change effects, lose it on a rewrite, break a signature or hash, or narrow a security or policy decision. | Over-gating forces upgrades for skippable data (git advises format version 0 when no extension is set); under-gating loses data or misapplies policy. | Read: skip test. Can you name one concrete wrong result if an old reader skips this member and carries on? | SHOULD |

## Judgment tests

**Version-sniffing test** (JDOC-EVO-03). Question: what decides which shape this consumer parses? (1) Find the branch that selects a parser or a field path. (2) If it reads `--version`, a release string or a date, it fails. (3) If it reads `schema_version`, tests for a field or checks a `capabilities` entry, it passes. Passes: `if "zz_resume" in start["capabilities"]: ...`. Fails: `if semver(tool_version) >= (2, 3): parse_v2(doc)`.

**Same-key-same-meaning test** (JDOC-EVO-06). Question: could a consumer written against the previous release compute a wrong answer, not an error, from this output? (1) For each changed serializer, formatter, `description` or `pattern`, take a value the old release emitted at that key. (2) Compute what the new release emits for the same input. (3) Different unit, scale, identifier format or enum meaning at the same key and type: add a `semantic` row and bump. Passes: a faster digest routine with byte-equal output. Fails: `timeout_ms` that now holds seconds, or an `id` that drops its `name@` prefix.

**Document-class test** (JDOC-EVO-19). Question: who writes this document, who reads it, and how far apart can their versions be? (1) A human writes it: A when one tool version reads it, A' when several do. (2) The tool writes and rewrites it: B. (3) Callers read it: C; many tool versions read it as data: D. Passes: a lock reader whose doc comment says "class B: written by this tool, refused when newer". Fails: `deny_unknown_fields` on an index entry type that two released versions read.

**Skip test** (JDOC-EVO-30). Question: if an old reader skips this member and carries on, what goes wrong? (1) Name the concrete result: a file written wrong, a permission widened, a signature accepted for content it did not cover, the member lost on save. (2) Any one named: gate it with `requires`. (3) Only a display line is lost: add it as a plain additive member. Passes: `requires: ["layer_signing"]` on a manifest whose signature covers the new layers. Fails: `requires: ["display_color"]` on a field that only tints output.

## Wrong and right

A marker copied from a neighbour, then the pinned form (JDOC-EVO-01, 02):

```json
{"version": "1.0", "items": []}
{"properties": {"version": {"type": "integer", "format": "uint32", "minimum": 0}}}
```

```json
{"schema_version": 1, "items": []}
{"properties": {"schema_version": {"type": "integer", "const": 1}}}
```

A consumer that never checks the marker and crashes on a new status, then the tolerant consumer (JDOC-EVO-13, 17):

```python
doc = json.loads(proc.stdout)
for item in doc["items"]:
    if Status(item["status"]) is Status.FAILED:  # ValueError on the next added status
        failed += 1
```

```python
doc = json.loads(proc.stdout)
if doc.get("schema_version") not in SUPPORTED:
    sys.exit(
        f"report schema_version {doc.get('schema_version')} not in {sorted(SUPPORTED)}: upgrade this script"
    )
for item in doc["items"]:
    if item["status"] == "failed":
        failed += 1
    elif item["status"] not in KNOWN:
        unknown.append(item["status"])  # raw value kept, never success
```

A wire reader that bricks on the next release, then one that tolerates and preserves (JDOC-EVO-14, 31):

```rust
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)] // class D: two released versions read this file
struct Entry { name: String, digest: String }
```

```rust
#[derive(Deserialize, Serialize)]
struct Entry { name: String, digest: String,
    #[serde(flatten)] extra: BTreeMap<String, serde_json::Value> } // written back unchanged
```

## What agents get wrong here

Ranked by how often they bite, most frequent first.

1. **Strictness by reflex.** "Strict is safer" applied per type: `deny_unknown_fields` or `extra="forbid"` on every model, an exhaustive consumer model generated from the schema (JDOC-EVO-14, 19).
2. **Version by imitation.** The marker copied from the neighbouring tool: `version`, `schemaVersion`, the string `"1"`, Terraform's `"1.0"`, a nested marker, a bare-array root, the tool's semver (JDOC-EVO-01, 02).
3. **Unchecked consumer.** Output parsed as though it never changes: no marker check, the marker found by position in a sorted document, a branch on `--version` text (JDOC-EVO-13, 03).
4. **Bump miscalibration.** A bump on every added field, an in-place rename "for consistency", a scalar retyped to an object, a deprecated field removed in a minor release, a unit changed under the same key, a new key emitted beside the old one with no deprecation mark (JDOC-EVO-05, 08, 06).
5. **Enum direction inverted.** An exhaustive `match` over a status or a stream record `type`, `#[serde(other)]` called open while it loses the value, an unknown status mapped to success, a new value added to an enum the baseline never marked open (JDOC-EVO-17, 16).
6. **Lossy tolerant rewrite.** serde defaults on a lock reader, then a rewrite that drops a newer member; a hand-edited lock instead of a regenerated one (JDOC-EVO-31, 23, 07).
7. **Gate by reflex, or gate removed as clutter.** `requires` on display-only data, an empty `requires: []`, a gate key deleted in a cleanup, `requires` added with no marker bump so older readers ignore it (JDOC-EVO-30, 29).
8. **Parser trust.** `json.loads` on authored JSON, where duplicates collapse to the last value, and the schema treated as a duplicate-key defence (JDOC-EVO-24).
9. **Contract leak.** A deprecation warning written into the stdout JSON, or a spec that says "readers should be lenient" with no MUST-ignore rule. UX-AGENT-03 catches the stdout leak; the document-class table above is the MUST-ignore rule.

As a caller: check `schema_version` before the first other key, keep unknown enum values as data, and decide success from the exit code, never from a value you did not recognise.
