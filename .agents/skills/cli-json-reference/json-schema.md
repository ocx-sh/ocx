---
title: JSON Schema authoring, generation and LLM profiles
summary: JSCH rows for the published JSON Schema document, covering the dialect, the `$id` grammar and version bumps, closure per document class, the `allOf` trap, null in TOML schemas, `format` and extension keywords, the TOML `#:schema` binding, generation and goldens, fixtures, descriptions and examples, self-consistency, and the derived `llm-portable` profile for LLM structured output and strict tools, with the schema lint, schema diff, pinned validator and portable greps that prove them
---

# JSON Schema authoring, generation and LLM profiles

Owns the published JSON Schema document itself: its dialect, `$id`, closure, `format` and extension keywords, how a config file binds to it, how it is generated, published and tested, its descriptions and examples, whether it can fail at all, and the derived schema an LLM API consumes. Rows JSCH-01 to 25. Numbers 20 and 21 are retired and not reused. JSCH-15 is a pointer: code-docs SRF-03 governs what every `description` may contain (a doc comment leaks into the schema whole). Key and enum case, integer bounds and the shared timestamp `$ref` are `naming-and-encoding.md`'s. Null versus absent, the envelope and the sentinel exemption of the LLM profile are `document-shape.md`'s. The version-marker spelling, the breaking-change table, `deprecated` marking and reader strictness in code are `versioning.md`'s. Config-key names in a `role = "config"` schema are `flag-env-config.md`'s. Instance validation of emitted samples, the schema-diff change codes, the ledger, exemptions and the pinned validator are `checks.md`'s (all siblings in this skill). MCP tool naming, input-validation errors, input-schema basics, the no-parameter form, `outputSchema` and the tool count are UX-AGENT-15 to 22.

Scope: every row binds schemas that a family tool publishes, the tools `vocabulary.toml` lists under `[[tool]]`. A foreign schema's hits print as `info:` notes, never findings. A borrowed schema, one whose format a third-party spec defines (SARIF, SPDX, CycloneDX, OCI, `package.json`, an upstream object model the tool mirrors), is exempt as a whole through its `contract.toml` entry `borrowed = "SARIF 2.1.0"`, never key by key. It still runs JSCH-22 and JSCH-23.

Contents: [Dates and versions](#dates-and-versions) · [Variables and commands](#variables-and-commands) · [Schema lint](#schema-lint) · [Schema diff and goldens](#schema-diff-and-goldens) · [Validator, HTTP and MCP probes](#validator-http-and-mcp-probes) · [Source greps](#source-greps) · [Reading heuristics](#reading-heuristics) · [Judgment tests](#judgment-tests) · [Wrong and right](#wrong-and-right) · [What agents get wrong here](#what-agents-get-wrong-here)

## Dates and versions

| Fact | Source | Date | Re-check |
|---|---|---|---|
| 2020-12 is the current dialect. The announced "stable" JSON Schema release (unknown keywords disallowed, `x-` named as the extension convention, `format` validated by default) has not shipped | [json-schema.org blog](https://json-schema.org/blog/posts/stable-json-schema), 2025-01-13 | checked 2026-12-11 | each refresh. A release adds a new `$schema` URI and leaves 2020-12 valid |
| `format` is an annotation by default, and validators disagree: 270 findings across 29 validators | [JSON Schema format test suite](https://json-schema.org/blog/posts/gsoc26-format-test-suite), 2026-08-24 | read 2026-12-11 | 12 months |
| schemars 1.x always emits a null union for `Option<T>` (since 1.0.0-alpha.18; `option_nullable` removed in rc.2), changed output structure in 1.0.2, 1.1.0, 1.2.0, 1.2.1 and 1.2.3, and calls the `schema_for!` default dialect "liable to change" | [schemars CHANGELOG](https://raw.githubusercontent.com/GREsau/schemars/master/CHANGELOG.md), [docs.rs 1.2.3](https://docs.rs/schemars/1.2.3/schemars/generate/struct.SchemaSettings.html) | 2026-12-11 | each schemars minor. The JSCH-06 golden catches the change |
| pydantic 2 `model_json_schema()` defaults to `mode="validation"`; zod 4 `toJSONSchema` defaults to `io: "output"` | [pydantic JSON Schema](https://pydantic.dev/docs/validation/latest/concepts/json_schema/), [zod JSON Schema](https://zod.dev/json-schema) | read 2026-12-11 | each major |
| Ajv 8.20.0 with ajv-formats 3.0.1 enforces `int32` and `int64`, throws on `uint32` in strict mode, and cannot compile `iri-reference` or `idn-email`. python-jsonschema 4.26.0 and Ajv 8.20.0 disagree on draft-07 `$ref` siblings (pre-commit's SchemaStore schema) | measured | 2026-12-11 | each validator minor |
| Instance validator pin: `uvx check-jsonschema==0.40.0`. It exits 1 for an invalid instance, a parse failure and a missing schema alike | measured | 2026-12-11 | each release. The pin and its flags are `checks.md`'s |
| SchemaStore requires draft-07 and says "Do not blindly add `additionalProperties: false`"; ruff 0.17.7 and uv 0.13.14 publish draft-07 for it | [SchemaStore CONTRIBUTING.md](https://raw.githubusercontent.com/SchemaStore/schemastore/master/CONTRIBUTING.md) | read 2026-12-11 | 12 months |
| A `"$schema"` key in a TOML config: 2 of 2 measured family CLIs reject it (one exits 78), ruff 0.17.7 fails with `TOML parse error at line 1`, uv 0.13.14 warns, cargo 1.100.1 is silent | measured | 2026-12-11 | each release of a tool you bind |
| OpenAI strict (Structured Outputs, function calling): every property required, null unions allowed, constraints accepted except on fine-tuned models, root `anyOf` rejected, 5000 properties, 10 levels, 1000 enum values, 120,000 characters. With `strict` omitted the Responses API silently degrades to non-strict | [structured outputs](https://developers.openai.com/api/docs/guides/structured-outputs), [function calling](https://developers.openai.com/api/docs/guides/function-calling) | read 2026-12-11 | 90 days (next 2027-03-11), and at once on a new model family or API version |
| Anthropic strict (structured outputs, strict tools): HTTP 400 on `minimum`, `minLength`, `oneOf`, recursion and external `$ref` on the raw API (only the SDK strips them). Caps: 20 strict tools, 24 optional parameters, 16 union-typed parameters (a `["T","null"]` counts), 180 s compile. Optional properties and `const` allowed | [structured outputs](https://platform.claude.com/docs/en/build-with-claude/structured-outputs), example header `anthropic-version: 2026-10-21` | read 2026-12-11 | 90 days, and at once when the example header moves past `2026-10-21` |
| Gemini structured output strips eight keywords silently and returns 400 `INVALID_ARGUMENT` when too complex; function `parameters` is an OpenAPI subset, `parametersJsonSchema` is JSON Schema, `default` is ignored | [structured output](https://ai.google.dev/gemini-api/docs/structured-output), [function calling](https://ai.google.dev/gemini-api/docs/function-calling) | read 2026-12-11 | 90 days |
| MCP 2026-07-28: no automatic network `$ref` dereference (a client SHOULD reject an unresolved external `$ref`), `x-mcp-header` reserved, `structuredContent` may be any JSON value | [MCP tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools), [MCP basic](https://modelcontextprotocol.io/specification/2026-07-28/basic) | read 2026-12-11 | each MCP revision after 2026-07-28 |
| Gaps: OpenAI does not state its handling of `oneOf`, `const`, `default`, `examples` and `$schema`; Anthropic and Gemini publish no depth, property or enum limits (the profile takes OpenAI's as the floor); Gemini's keyword list is a "such as" list | vendor pages | 2026-12-11 | gap: the profile forbids or strips all of these, so no answer is needed to apply the rows |

**Pinned defaults**, each overridable once by an adopter: the 2020-12 dialect (JSCH-01); the `$id` grammar `https://<host>/schemas/<kind>/v<N>.json` (JSCH-02); the `tool-releases:` spelling in an editor schema's `$comment` (JSCH-03); closure per document class (JSCH-08); 100% description coverage (JSCH-14, `description_percent`); the all-required `llm-portable` shape and its keyword allowlist (JSCH-18). A registry-required draft is declared in the schema's `contract.toml` entry as `dialect = "draft-07"`. Every other override is one `[[pin]]` row in `exemptions.toml` naming the rule and its decision record.

## Variables and commands

`BIN` is the tool under test, and `"$BIN" schema --kind "$KIND"` stands for its own command that prints one schema kind (or your generator's). `SCHEMA` is one schema file, `ID` its `$id`. `CHECKS` is the `checks/` directory of this skill; `contract.toml`, `vocabulary.toml`, `exemptions.toml`, `ledger.toml` and `baseline/` sit where your repository keeps them (formats in `checks.md`).

```sh
CHECKS=.claude/skills/cli-json-reference/checks
# Schema lint: every schema contract.toml lists, no validator needed
python3 -I "$CHECKS"/schema_lint.py --contract contract.toml --vocabulary vocabulary.toml --exemptions exemptions.toml
# Schema diff: the release baseline against head, per direction
python3 -I "$CHECKS"/schema_diff.py --contract contract.toml --baseline baseline --ledger ledger.toml
# Metaschema check with the pinned validator
uvx check-jsonschema==0.40.0 --check-metaschema "$SCHEMA"
```

Exit 0 is the pass, 1 means findings, 2 means a usage error or a broken input file. `--must-only` exits 1 on MUST findings only. A `did not run:` line is a missing input, never a pass. The contract entry carries what the lint needs: `class`, `source_format`, `null_paths` (YAML only), `dialect`, `description_percent`, `closed_by_bump`, `published` and `borrowed`.

## Schema lint

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JSCH-01 | Declare `"$schema": "https://json-schema.org/draft/2020-12/schema"` at the root of every published schema, and emit draft-07 only as a generated copy for a registry that requires it, declared `dialect = "draft-07"`. **Pinned** (2020-12). | Agents copy `http://json-schema.org/draft-07/schema#` from training data, and `$defs` and `unevaluatedProperties` then change meaning per validator. ruff 0.17.7 and uv 0.13.14 publish draft-07 only because SchemaStore requires it. | Schema lint: no JSCH-01 line. | MUST |
| JSCH-02 | Give every published schema an absolute `$id` of the form `https://<host>/schemas/<kind>/v<N>.json`, where `<kind>` is the contract's `document` name with `_` turned into `-` and carries no version token, and `<N>` is a positive integer. **Pinned** (grammar). | 16 of 30 measured family `$id`s could not express a break (unversioned, absent, an unpinned CDN path, `-vN.schema.json`). A kind renamed `config-v2` creates a second version axis, and agents guess `<tool>-config.schema.json` from `--kind config` and get a 404. | Schema lint: no JSCH-02 line (`published = true` entries). | MUST |
| JSCH-08 | Close every object node by the class the schema's contract entry records: `input-strict`, `lock` and `llm-portable` closed with `additionalProperties: false` or `unevaluatedProperties: false`, `wire` closed in the writer and CI copy while every reader in code stays tolerant (JDOC-EVO-14), `output`, `input-fleet` and `extensible` open unless the marker bumps on every additive change (`closed_by_bump = true`), and `public-wire` open at its extension slots and closed elsewhere. **Pinned** (class table). | A closed output schema turns every added field into a break for validating consumers. An open strict-input schema lets the editor accept a typo the CLI rejects, and a closed editor schema read by five tool versions rejects keys a newer version supports: 13 of 14 SchemaStore input schemas are open on purpose. SARIF and CycloneDX close safely because every addition ships a new marker. | Schema lint: no JSCH-08 line. Class choice and `public-wire`: Read: closure-class test, "who writes this file, and how many reader versions read it?" | MUST |
| JSCH-09 | Close a composed schema with `unevaluatedProperties: false` on the composing node, never with `additionalProperties: false` on an `allOf` branch (or a `$ref` target used as one) whose sibling branch declares `properties` or a `$ref` to an object. | `additionalProperties` sees only its own subschema, so every instance carrying the sibling branch's field fails. A regression guard: agents write this routinely, and single-branch wrappers (63 harmless hits on 3 foreign schemas) no longer fire. | Schema lint: no JSCH-09 line. | MUST |
| JSCH-10 | Keep `null` out of every schema whose `source_format` is `toml` (no `"null"` in a `type` array, no `{"type": "null"}` arm, no `default: null`), allow it in a `yaml` schema only at the entry's `null_paths`, and strip it in a post-pass inside the generator so the golden covers the post-pass. | TOML has no null, and the unions lead editors to offer `null` and LLMs to write `x = ""`. Measured: 176 null-union nodes in one CLI's goldens, 98 in another, 343 in ruff's and 276 in uv's published schemas. One third-party schema stripped the arm and kept 49 `default: null` values. | Schema lint: no JSCH-10 line. | MUST |
| JSCH-11 | Use a `format` from the 2020-12 registry or an OpenAPI numeric format the pinned validator enforces (`int32`, `int64`, `float`, `double`), never `uint*` or an invented value such as `semver`, and express integer ranges as `minimum` and `maximum`. | `uint32` is inert in every validator and Ajv strict throws on it, so the bound is never checked. Measured: 66 `uint*` values in one CLI's report schemas, 8 in another's plus `format: uint` on 2 MCP parameters; a published Cargo manifest schema invents `semver`. | Schema lint: no JSCH-11 line. | SHOULD |
| JSCH-12 | Prefix every keyword outside the declared dialect's vocabulary with `x-<owner>` (regex `^x-[a-z0-9]+(-\|$)`), keep it annotation-only, and in a draft-04 to draft-07 schema give a `$ref` node no sibling but `title`, `description`, `default`, `examples`, `$comment` and `x-` annotations. | Ajv strict fails compilation on a bare `enumDescriptions` or `markdownDescription`. Draft-07 ignores `$ref` siblings, so python-jsonschema 4.26.0 accepts an instance that Ajv 8.20.0 rejects; `additionalItems` beside a single-schema `items` does nothing (20 nodes in JSON Resume). | Schema lint: no JSCH-12 line (key walk). Dialect-matched Ajv strict compile: the pinned command in `checks.md`. | SHOULD |
| JSCH-14 | Give the root a `title` and `description`, and every property and every `oneOf`/`anyOf` member carrying `const` or `enum` a non-empty `description`, and never lower the entry's `description_percent`. **Pinned** (100%). | LLMs and editors read `description` first. 4 measured handwritten schemas were described at 8 of 43, 0 of 7, 0 of 13 and 20 of 31; generated ones reached 91.6%. A `markdownDescription` with no `description` counts as undescribed. | Schema lint: no JSCH-14 line (prints `info: JSCH-14 coverage N%`). | SHOULD |
| JSCH-18 | Hand an LLM structured-output API or strict tool only the `llm-portable` profile that a committed transform derives from the published `wire` schema: root `type: object`, every object closed, every property required, no null unions, a one-element `enum` instead of `const`, allowlisted keywords only, and every stripped constraint restated in its property's `description`. **Pinned** (shape and allowlist). | Vendors compile schemas into grammars and fail differently: Anthropic's raw API returns 400 on `minimum` and `oneOf`, Gemini drops eight keywords silently, OpenAI strict demands all-required. A `wire` schema passes OpenAI and Gemini with 200, so the agent believes it is portable. 4 MCP tools of one measured server passed 0 of 4 strict checks. | Schema lint with `class = "llm-portable"`: no JSCH-18 line. Derived equality: see block JSCH-18. | MUST |
| JSCH-22 | Make the root of every published schema constrain the instance with `type`, `properties`, `$ref`, `oneOf` or `anyOf`, and name the entry pointers of a definitions-only file in a root `$comment` so nobody uses it as a root schema. | The MCP specification's `schema.json` holds only `$schema` and `$defs`: Ajv accepts `null`, `"x"` and `{"jsonrpc":"nope","id":{},"method":42}` against it, so `check-jsonschema --schemafile schema.json` passes every message. | Schema lint: no JSCH-22 line. Vacuity probe: see block JSCH-22. | MUST |
| JSCH-23 | Make every `$ref` resolve without the publisher's private resolver (local, bundled at build, or an absolute URI that answers 200 under `curl -sSL` and names a tag or version path, never `main`, `master`, `HEAD` or `latest`), and put no absolute-URI `$ref` in an MCP `inputSchema` or `outputSchema`. | SchemaStore's pyproject schema carries 29 relative `$ref` files and package.json 9: Ajv fails `can't resolve reference`, so they compile only inside the registry's resolver. MCP 2026-07-28 lets clients reject an unresolved external `$ref`. | Schema lint: no JSCH-23 line (local refs; absolute refs print `did not run: JSCH-23 (network)`). Absolute targets: see block JSCH-23. | SHOULD |
| JSCH-24 | Keep every member of one `enum` distinct after lowercasing and removing `-`, `_` and spaces, and record a deliberate case-distinct pair as one `[[exemption]]` row per pointer. | A normalising reader merges two values that an exact reader keeps apart: SPDX 2.3 lists both `PERSISTENT-ID` and `PERSISTENT_ID`. Strict LLM output does not guarantee enum casing. | Schema lint: no JSCH-24 line. | SHOULD |

JSCH-08 notes. An object with no `properties` is a map and is closed only when it has `patternProperties` in a closed class; an `additionalProperties` that is a schema is a declared map and always passes. A schema for a file that one service reads at one version is `input-strict`, even when a catalog serves it to editors; `input-fleet` needs two reader versions a user can run at once, and gets typo detection from a closed lint copy derived at test time. Check `output` samples against a closed copy derived at test time and never published.

JSCH-18 allowlist: `type` (object, array, string, integer, number, boolean, never a list), `properties`, `required`, `additionalProperties` (only `false`), `items`, `enum`, `anyOf` (never beside `type` or `properties`), `$defs`, local non-recursive `$ref`, `title`, `description`, `minItems` (0 or 1) and `format` (`date-time`, `date`, `time`). Maps become `{key, value}` arrays. Stay within 10 levels, 5000 properties, 1000 enum values in total, 250 per enum and 120,000 characters. The transform strips `$schema`, `$id`, `$comment`, `examples` and `default`, writes each removed constraint to `removed.json`, and the server enforces it. "Unset" is a documented sentinel that the transform maps back to absence before the value re-enters a family document. The OpenAI null-union form belongs only in a vendor-specific profile.

```sh
# JSCH-18: after re-running the committed transform into regen/, both files are byte-equal. Then read each removed.json entry: its literal text appears in that property's description.
cmp -- regen/tool.llm.json schemas/tool.llm.json
cmp -- regen/removed.json schemas/removed.json
# JSCH-22: the vacuity probe. All three instances passing (exit 0) is the finding.
printf 'null\n' > p1.json; printf '"x"\n' > p2.json; printf '{"zz":1}\n' > p3.json
uvx check-jsonschema==0.40.0 --schemafile "$SCHEMA" p1.json p2.json p3.json
# JSCH-23: absolute $ref targets. A main, master, HEAD or latest segment is the finding on sight; curl -sSL each other target for a final 200.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.schema.json' ':(glob)**/schemas/**/*.json' \
  | xargs -0 -r grep -H -n -o -E -e '"\$ref"[[:space:]]*:[[:space:]]*"https?://[^"]*"' --
```

## Schema diff and goldens

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JSCH-03 | Ship a breaking change (as `versioning.md` classifies it) at `v<N+1>.json`, keep every earlier major served, keep the URL for additive changes, and validate each document against the `v<M>.json` its own in-band marker names; an editor schema (`input-strict`, `input-fleet`) keeps its URL and records `tool-releases: <range>` in its root `$comment` instead. **Pinned** (`tool-releases:` spelling). | A URL is a pin, and reusing it for a break silently invalidates every pinned consumer. The marker selects the schema per file, so a lockfile at an older supported major is not drift and must not be "fixed" to the newest `$id`. | Schema diff: no JSCH-03 line. Editor schemas: see block JSCH-03. | MUST |
| JSCH-06 | Gate every generated schema with a byte-equal golden per kind in CI, fail when a kind has no golden or a golden has no kind, and change a golden only in a commit that names the schema change. | Without a golden, a `cargo update` silently changes a published contract: schemars changed output in five 1.x releases. One measured CLI had goldens for 4 of 7 kinds; a parsed-value comparison or a `trim()` hides a byte change. | See block JSCH-06. | MUST |

```sh
# JSCH-03: schemas whose text has no tool-releases: range. Read each listed file: an input-strict or input-fleet entry is the finding.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.schema.json' \
  | xargs -0 -r grep -L -F -e 'tool-releases:' --
# JSCH-06: regenerate one kind and compare bytes after dropping CR. Any cmp output is the finding.
"$BIN" schema --kind "$KIND" > regen.json
tr -d '\r' < regen.json > a.json; tr -d '\r' < "golden/$KIND.json" > b.json
cmp -- a.json b.json
# JSCH-06: a golden test that trims either side. Any hit is the finding.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*golden*' \
  | xargs -0 -r grep -H -n -E -e '\.(trim|trim_end|trimEnd|strip|rstrip)\(' --
```

## Validator, HTTP and MCP probes

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JSCH-04 | Publish every kind the tool can generate at its `$id` with a final HTTP 200 and a body equal to the generator output, derive the publish list from the kind list and never hand-list it, and keep the version token of `title`, `$id`, the served path and the marker's `const` in agreement. | One measured CLI hand-listed 6 publish outputs for 7 kinds, and the seventh `$id` answers 404. SPDX 2.3 names itself 2.3.1 in `title`, 2.3 in `$id`, lives at `support/v2.3`, and its `$id` answers 301 then 404. | See block JSCH-04. | SHOULD |
| JSCH-07 | Give every handwritten schema `valid/` and `invalid/` fixtures, each invalid fixture failing for the `(path, message substring)` that `check-jsonschema -o json` prints, recorded in `expected-reasons.txt`, and list each deliberate disagreement with a hand-rolled loader. | Handwritten schemas drift from their readers: 4 measured ones had 0 tests. An invalid fixture that fails for the wrong reason, or does not parse, proves nothing. | See block JSCH-07. | SHOULD |
| JSCH-17 | Give each document schema a root `examples` entry and every identifier, pattern-bearing, timestamp, duration or unit-bearing property an `examples` entry, and make every `default`, `const` and example validate against its own node. | Agents copy examples and editors insert defaults literally. One third-party schema has 49 of 206 `default` values its own node rejects; SARIF has `"type": "string", "default": []`. 30 measured family schemas held 7 examples, none generated. | See block JSCH-17. | SHOULD |
| JSCH-19 | Keep a server's strict tools at 20 or fewer, optional parameters at 24 or fewer and union-typed parameters at 16 or fewer in total, prefer 0 optional and 0 union-typed, and keep the caps with a `read_on` date per vendor in one profile file re-read every 90 days. | Anthropic returns 400 above these caps (read 2026-12-11). One measured MCP server exposes 21 union-typed parameters read-only and 24 with writes. Vendor facts age: one research round missed an OpenAI constraint change within weeks. | See block JSCH-19. A `read_on` older than 90 days is a finding. | SHOULD |

```sh
# JSCH-04: one kind. A final 200 and empty cmp output pass. A final URL other than $ID needs a registry line naming the canonical host.
"$BIN" schema --kind "$KIND" > generated.json
curl -sSL -o served.json -w '%{http_code} %{url_effective}\n' "$ID"
jq -S . generated.json > a.json; jq -S . served.json > b.json
cmp -- a.json b.json
# JSCH-07: every valid fixture passes in one call; every invalid fixture fails in its own call, for the reason in expected-reasons.txt.
git ls-files -z -- ':(glob)fixtures/valid/*.json' \
  | xargs -0 -r uvx check-jsonschema==0.40.0 -o JSON --schemafile "$SCHEMA" --
git ls-files -z -- ':(glob)fixtures/invalid/*.json' \
  | xargs -0 -r -n 1 uvx check-jsonschema==0.40.0 -o JSON --schemafile "$SCHEMA" --
# JSCH-17: list every default, const and examples value with its node; validate each against that node. Then validate the root example.
jq -c 'paths(type == "object" and (has("default") or has("const") or has("examples"))) as $p | {pointer: $p, node: getpath($p)}' "$SCHEMA"
jq '.examples[0]' "$SCHEMA" > example.json
uvx check-jsonschema==0.40.0 --schemafile "$SCHEMA" example.json
# JSCH-19: tools.json is the captured tools/list result of the strict tools. Prints the optional, then the union-typed parameter total.
jq '[(.result // .).tools[].inputSchema | (.required // []) as $r | (.properties // {}) | keys[] | select(. as $k | $r | index($k) | not)] | length' tools.json
jq '[(.result // .).tools[].inputSchema.properties // {} | .[] | select((.type | type) == "array" or has("anyOf") or has("oneOf"))] | length' tools.json
```

## Source greps

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JSCH-05 | Generate each schema from the type the program parses (input) or emits (output), naming the dialect and the contract at the call site (schemars `SchemaSettings::draft2020_12()` with `.for_deserialize()` or `.for_serialize()`, pydantic `mode=`, zod `io` and `target`), and hand-write one only where no such type exists. | Two sources of truth drift, and every generator default is a choice the agent did not see: pydantic defaults to validation, zod to output, schemars may change its dialect. ruff and uv generate draft-07 through `SchemaSettings::draft07()`. | See block JSCH-05. | SHOULD |
| JSCH-13 | Make the scaffolder write a `#:schema <url>` comment on line 1 of a TOML config and never a `"$schema"` key, and give a JSON config schema a root `"$schema": {"type": "string"}` property that its loader accepts. | Two measured family CLIs and ruff 0.17.7 reject the key, so the editor hint bricks the config; uv 0.13.14 warns and cargo 1.100.1 ignores it. A closed JSON config schema rejects the editor's own `$schema` line. | See block JSCH-13. With a scaffolder: line 1 of its output starts `#:schema `. | SHOULD (MUST NOT where the loader rejects the key) |
| JSCH-25 | Set `strict: true` explicitly on every function tool and `json_schema` response format built for OpenAI. | With `strict` omitted, the Responses API normalises the schema or silently falls back to best-effort calling; with `strict: true` an unsupported schema is an error. | See block JSCH-25. | SHOULD |

```sh
# JSCH-05: Rust call sites with an implicit or draft-07 dialect. A schema_for! or draft07 hit is the finding; read each into_root_schema_for chain for draft2020_12() and for_serialize() or for_deserialize().
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -E -e 'schema_for!\(' -e 'SchemaSettings::draft07\(' -e 'into_root_schema_for' --
# JSCH-05: pydantic and zod calls with no options. Any hit is the finding; read calls with options for mode=, io and target.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.ts' \
  | xargs -0 -r grep -H -n -E -e 'model_json_schema\(\)' -e 'toJSONSchema\([^,)]*\)' --
# JSCH-13: a $schema key in a TOML file. Any hit is the finding; bind with a #:schema URL comment on line 1.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.toml' \
  | xargs -0 -r grep -H -n -E -e '^[[:space:]]*"?\$schema"?[[:space:]]*=' --
# JSCH-25: OpenAI tool and response-format definitions. Read each hit: it carries strict: true (Python True); an explicit false needs an allowlist reason.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' \
  | xargs -0 -r grep -H -n -E -e '"type"[[:space:]]*:[[:space:]]*"(function|json_schema)"' -e "type:[[:space:]]*['\"](function|json_schema)['\"]" -e 'strict[[:space:]]*[:=][[:space:]]*(false|False)' --
```

## Reading heuristics

No script decides this row. A review reports it as `unverified: reading heuristic` and never counts it toward a pass rate.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| JSCH-16 | Make each optional property's `description` state what the value means, its unit or format, and what absence means (the default). | Under strict LLM modes the description is the only place a default or a stripped constraint reaches the model, and a caller cannot otherwise decide whether to omit the property. | Read: default-and-unit test, "from the description plus the node's `default`, `minimum`, `maximum`, `format` and `enum`, can a caller decide to omit this property and name the unit of a value they pass?" | SHOULD |

## Judgment tests

**Closure-class test** (JSCH-08). Question: who writes this file, and how many reader versions read it? (1) A person writes it: `input-fleet` if two reader versions a user can run at once read it, else `input-strict`. (2) The tool writes it: `lock` for lock and state files, `output` for `--format json`, `wire` for files many reader versions read, `public-wire` when third parties implement the protocol, `extensible` when third parties add keys. (3) Record the class in `contract.toml` and let the lint check closure. Passes: a config read by every installed release of the tool, open, with a closed lint copy. Fails: a `--format json` report schema with `additionalProperties: false` at every object.

**Default-and-unit test** (JSCH-16). Question: can a caller decide to omit this property, and spell a value it passes? (1) Read only the description and the node's `default`, `minimum`, `maximum`, `format` and `enum`. (2) Name what absence does. (3) Name the unit or format of a value. Both answered passes. Passes: `"Retry budget in milliseconds. Absent: 30000. At least 1."`. Fails: `"The timeout."` on an integer with no `default`.

**Consumer test** (JSCH-18, 25). Question: is this schema read by a validator, or compiled into a grammar by a model API? (1) A validator, an editor or a code generator: hand it the published schema. (2) A structured-output API, a strict tool or an MCP tool definition: hand it the derived `llm-portable` profile, never the published one. (3) For OpenAI, set `strict: true`. Passes: the server registers `tool.llm.json` produced by the transform. Fails: the server passes the `wire` schema because OpenAI answered 200.

## Wrong and right

`additionalProperties` on an `allOf` branch rejects the sibling's field (JSCH-09):

```json
{"allOf": [{"$ref": "#/$defs/base"}, {"properties": {"tag": {"type": "string"}}, "additionalProperties": false}]}
```

```json
{"allOf": [{"$ref": "#/$defs/base"}, {"properties": {"tag": {"type": "string"}}}], "unevaluatedProperties": false}
```

A TOML config bound by a key, then by the directive (JSCH-13):

```toml
"$schema" = "https://example.com/schemas/config/v1.json"
jobs = 4
```

```toml
#:schema https://example.com/schemas/config/v1.json
jobs = 4
```

A generated `wire` property handed to a model, then the `llm-portable` form (JSCH-10, 18):

```json
{"mode": {"const": "fast"}, "retries": {"type": ["integer", "null"], "minimum": 1}}
```

```json
{"mode": {"enum": ["fast"], "description": "Always fast."},
 "retries": {"type": "integer", "description": "Retry count, at least 1. 0 means the server default."}}
```

## What agents get wrong here

Ranked by how often each class bites in measured family and held-out schemas.

1. **Generator default trusted.** `Option<T>` ships a null union into a TOML schema, a post-pass leaves `default: null`, every parameter becomes optional, the whole doc comment becomes the description: 274 null nodes in two measured CLIs (JSCH-10, 17, 19; code-docs SRF-03).
2. **Training-era vocabulary.** `format: uint32`, an invented `format: "semver"`, draft-07 `$schema` with no registry asking for it, bare `enumDescriptions`, `definitions` in a 2020-12 schema; the `format` symptom alone is 80+ family and 150+ held-out occurrences (JSCH-11, 01, 12).
3. **Published schema reused for an LLM.** OpenAI and Gemini answer 200, so the agent calls the schema portable; Anthropic then returns 400, Gemini drops `minLength`, an omitted `strict` degrades silently, and a `const` copied from one vendor's docs breaks another (JSCH-18, 19, 25).
4. **Identity reconstructed instead of read.** An unversioned `$id`, a URL guessed from `--kind`, a new kind never published, a stale build output trusted, `title` and `$id` naming different revisions (JSCH-02, 04).
5. **Golden treated as a flaky fixture.** The golden is regenerated to turn CI green, a generator bump rides in an unrelated commit, a break reuses the URL, an old lockfile is "fixed" to the newest `$id` (JSCH-06, 03).
6. **Closure misapplied.** `additionalProperties: false` on every output object, on an `allOf` branch, or on an editor schema read by several tool versions (JSCH-08, 09).
7. **Hand-written schema beside an existing type.** The agent copies a neighbouring `*.schema.json`, never runs the examples, and writes invalid fixtures that fail for an unrelated reason (JSCH-05, 07, 17).
8. **Schema that cannot fail.** A definitions-only file used as `--schemafile`, a `$ref` that resolves only in the publisher's registry, enum members that differ only in `-` versus `_`, a `default` its own node rejects (JSCH-22, 23, 24, 17).
9. **Schema bound as data.** A `"$schema"` key written into TOML for editor support, which bricks a strict loader (JSCH-13).
10. **Format trusted as validation.** An `email` or `uri-reference` read as checked because the validator passed, or `uint32` relied on as a bound (JSCH-11).
