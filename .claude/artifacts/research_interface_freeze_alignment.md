# Research: interface freeze rulings and rule-set alignment

## Metadata

**Date:** 2026-12-12
**Domain:** cli
**Triggered by:** the 0.7.0 interface freeze ([`plan_interface_freeze.md`](./plan_interface_freeze.md))
**Expires:** at the 1.0 release

Part 1 is the naming rule the owner ruled, with every later ruling. Part 2 compares the
freeze design with the `cli-essentials` and `ux-essentials` rule sets. Where the two parts
and section 4 of the plan differ, the plan wins; `adr_interface_freeze.md` is the record.

## Part 1: Agreed naming rule for the 0.7.0 freeze (owner-ruled, binding)

Scope: names OCX writes or accepts on machine-facing surfaces: `--format json` report
fields and enum values, the error document and `error.detail` slugs, state and manifest
files OCX itself writes, flags, positional ids and `OCX_*` variables.

### Rules

- **R1 Thing first.** A name says what the thing is, in the glossary's term
  (`website/src/data/glossary.json`; its `avoid` forms are banned) or the domain's
  established word. A spelling a well-known tool or specification uses stays as it is:
  `certificate_oidc_issuer`, `certificate_identity`, `issuer`, bare `digest`.
- **R2 One concept, one name; one name, one value type.** The same concept is spelled
  the same in every report. The same field name never holds two different value types
  (for example an integer in one report and a list in another).
- **R3 Type words only to disambiguate.** `dir`, `file`, `path`, `url`, `name`,
  `identifier`, `digest`, `version`, `reference` are added only where the bare name reads
  two ways: it collides with a sibling in the same object, or the same bare word means
  something else in another report. When a word is needed, use the widest word that is
  true and will stay true: `path` rather than `file` or `dir`, unless the value can only
  ever be that kind. Never put a type word on a reference that accepts several forms (a
  key reference, an issuer, an identity, a source that may be a file, URL or OCI
  reference). Existing accurate `_dir`, `_file`, `_path` names stay (IC-08).
- **R4 Always, on JSON that OCX writes.** Instants end `_at`. Durations carry the unit. A byte count ends `_bytes`; `size` is kept only where the row
  describes an OCI blob or layer (ruled 2026-12-12). Integer counts end `_count`, and an
  object grouping counts is `<noun>_counts`; the owner wants this applied everywhere,
  released or not, with no exceptions. Lists are plural nouns. Booleans are adjectives or
  past participles, never a plural noun. A dry run is a `would_<verb>` status value,
  never a boolean. Unset keys are omitted, never `null` (IC-04), except booleans and counts, which are
  always emitted (JDOC-SHAPE-09). The union tag is `type`
  (IC-05).
- **R5 Status vocabulary.** The per-row outcome field is `status`. Nothing to do is
  `unchanged`. Done is the verb's past participle when the enum belongs to one verb, and
  `succeeded` / `failed` when it spans several verbs. Also `skipped_<reason>`, `refused`,
  and `would_<verb>` for a dry run. Human prose is `message`. A stable machine slug is
  `detail`. `reason` is an enum of reasons.
- **R6 Released names change only for cause.** A name present in the v0.6.8 baseline
  (`crates/ocx_schema/contract/baseline/`) changes only when (a) the name is false for
  the value, (b) it breaks R2, (c) it is a glossary `avoid` form, or (d) it is a count
  without `_count` (R4). "Lacks a type word" alone is never a reason. Unreleased names
  follow R1 to R5 freely.
- **R7 Package identity.** A package row has `identifier`, and when the digest is known
  also `pinned_identifier` and `digest`. One shared type owns all three keys; `digest` is
  bare. There is no `tag` key. A field naming the *declaring* package as provenance may
  stay `package` when its type is a package identifier.
- **R8 JSON breaks hard.** No old and new key side by side.
- **R9 Flags and variables have their own convention**, not derived from JSON. A flag
  names the thing; a type word only tells sibling flags apart; an existing accurate flag
  or variable is not renamed for style; env = `OCX_` + flag (IC-13). A renamed flag keeps
  a hidden alias that warns once and is removed at 1.0 (ruled 2026-12-12; was 0.8.0).
- **R10 Authored documents** (patch.v2 rule documents, config.v2, `ocx.toml`) are a small
  language for a person. Keys may be keywords and none is renamed. A report that echoes
  an authored key keeps the authored spelling. A value that selects by pattern is named
  for what it matches, with no `_pattern` suffix; a path pattern uses `path`.
- **R11 Published keys stay.** Keys of already-published formats (package metadata
  including `entrypoints`, `ocx.lock`, `ocx.toml`, the index wire as of v0.6.8, OCI
  annotations) keep their spelling. Entry point (declared by a package) and launcher (a
  generated executable) are different concepts and are never renamed into each other.
- **R12 State files.** The on-disk layout under `OCX_HOME` is not an interface. A state
  file OCX writes may be renamed freely when unreleased. When released, only when the
  name is wrong, and the note must say what happens to state already on disk.

### Decided renames

- `ocx login --verify` / `--no-verify` becomes `--probe` / `--no-probe`.
- Launch record `project_root` becomes `project_dir`.
- Config-chain state `format` becomes `schema_version`.
- Index catalog `expires` becomes `expires_at`.
- `PackageInspect.pinned_digest` becomes `digest` (R7).
- Maps keyed by identifier become `items` arrays in the install, find, pull, warm and
  describe reports, with `identifier` in each row.
- `dry_run` booleans become status values (R4).

### Decided to stay

`--index`, `--index-repo`, `--export-file`, `OCX_TOOLCHAIN_PINNED`, `OCX_TOOLCHAIN_DIR`,
`OCX_CONSENT_PATHS`, `certificate_oidc_issuer` and `--certificate-oidc-issuer`, the
metadata key `entrypoints`, every key of the patch.v2 and config.v2 documents.

### Rulings added after the final rescan (2026-12-11)

- R4/R6: an instant ends `_at` everywhere, released or not (same standing as counts). `BuildInfo.timestamp` to `built_at`, `CommitInfo.timestamp` to `committed_at`.
- R7: the shared package identity type applies to every report type that carries a package, including the 15 without a rename today.
- R4/R5: the dry-run and status vocabulary applies to the 5 values the follow-up sweep found; vendor manifest `link_mode` to `link_modes`.
- Launch record union tag `kind` to `type`.
- The 8 low-confidence renames are not taken.
- Final list: `final-rename-list.md` (192 planned rows plus the accepted follow-up groups).

### Rulings after the rule-set alignment (2026-12-12)

Source: `alignment/alignment-report.md` (cli-essentials and ux-essentials rule sets against this design).

- **Alias life.** A deprecated flag or variable spelling is removed at 1.0, not in 0.8.0. After removal it prints `error: <old> was removed in 1.0.0` and `help: use <new>`. The warning line is `warning: <old> is deprecated and will be removed in 1.0.0; use <new>`.
- **Invalid environment value.** An invalid value in an `OCX_*` variable is a configuration error, exit 78, in 0.7.0. No silent fallback to the default.
- **Exact missing name.** A list command given an exact name that does not exist (`ocx index list nosuch/pkg`) fails with a `not_found` error document, exit 79. A filter with no match stays exit 0 with `"items": []`.
- **`--check`.** Every `--check` command exits 0 when nothing would change and one new, dedicated code when work is pending. The code is one no error uses; the number is chosen in the plan (free: 66 to 68, 70 to 73, 76, 88 and above). 65 stays the data-error code only.
- **Byte sizes.** `size` stays where the row describes an OCI blob or layer (`Layer`, `CandidateOut`, `ChainOut`, `WatchMember`). Every other byte count ends `_bytes`: `carrier_bytes` stays, `written_size` becomes `written_bytes`.
- **Gate.** The Rust gate in `ocx_sdkgen` stays the authority for break detection against the release baseline. The rule set's shipped scripts run as a second lint lane with a `vocabulary.toml` registry. The project interface rule file shrinks to OCX's recorded pins and exemptions and the glossary link.

Applied without a ruling, because the rule set and this design agree or the cost is nil (full list: report sections 2 and 4): `error.retryable`; booleans and counts always emitted; no colour codes in JSON output; `<role>_digest` for every digest value; whole-second instants; root context flags accepted after the subcommand; `--version` and `-V`; a bare command group exits 64; tombstones for removed spellings before plugin lookup; `index sign --expires-in <DURATION>`; the stability level word `experimental` in place of `preview`.

Kept against the rule set, each with one recorded pin or exemption (report sections 3 and 5): the one-pass hard rename; the 11 error kinds; the execution record's camelCase envelope; the `ocx.toml` hyphen keys; `kind` as a category field; `package create --threads`; the released short letters; `--frozen`; env names derived from the flag; `patch freeze` and `index catalog`.

### Rulings on the plan (2026-12-12, plan mode)

- **No runtime opt-in** for experimental commands: no flag, variable or config key in
  0.7.0. The level is a label in help, `cli.json` and the documentation. A follow-up issue
  proposes a feature-flag system. This replaces the earlier "preview opt-in" ruling.
- **Pause file** (`pause.json`, released in 0.6.8): the key becomes `pause_ends_at` and an
  old file is discarded. An upgrade lifts a pause that is active on that host.
- **Exit issues** ocx-sh/ocx#569 and ocx-sh/ocx#276 are settled in this series, because
  `error.retryable` freezes the 69 and 75 split.
- **Commits**: about 25, one per user-facing change. An exception to the squash preference
  for this series only.
- **Pushes**: the integration branch is pushed as a draft pull request after each phase.
- **Consumer grants**: setup-ocx, www-setup, ocx-mirror-sdk, ocx-sdk-python. ocx-mirror and
  rules_ocx were granted earlier. e2e-index and the pinned fleet stay with the owner.
- The approved plan is `plan_interface_freeze.md`; its section 4 lists 16 corrections that
  override this file and the alignment report where they differ.


## Part 2: Alignment of the 0.7.0 freeze design with the cli-essentials and ux-essentials rule sets

Date: 2026-12-11. Research only; no repository file changed by this review.

Inputs: 13 rule readers with one adversarial verifier each, 4 measurement runs of the
shipped check scripts, 1 completeness critic (31 agents). Verifier verdicts on the readers' claims: 126 confirmed, 48 corrected,
2 refuted. Seven measured facts were probed again by hand on `test/bin/ocx` (0.7.0 dev
build of 2026-12-05) and all held; they are marked *(probed)*.

Reading guide: **Adopt** means the earlier design changes to match the rule set.
**Keep** means the earlier design stays and the deviation is written down once, as a pin
or an exemption, so the lint does not report it. **Owner** means the choice needs a ruling.

### 1. Verdict

The earlier design holds. The rule sets confirm its base: snake_case keys, `type` as the
union tag, `_at` instants, `_count` counts, `items` collections, omitted unset keys,
`schema_version` markers, the error document's four root keys, usage exit 64 and
config exit 78, a hard break by version bump plus ledger row, and a hidden alias for a
renamed flag. None of the 192 planned renames is overturned by a MUST rule.

The rule sets add work in three places the earlier design did not look at:

1. **Behaviour of the CLI at its edges**, not names: root flags that only work before
   the subcommand, removed commands that fall through to plugin lookup, a missing
   `--version`, JSON that carries colour codes on a terminal, a command group that
   exits 2 with no JSON document.
2. **Deprecation mechanics**: window length, one fixed warning line, a tombstone after
   removal.
3. **The gate**: the rule sets ship lint and diff scripts with a wider rule list than
   the Rust gate, and a vocabulary registry file OCX does not have.

### 2. JSON: adopt

| # | Change | Rule | Cost |
|---|---|---|---|
| J1 | `error.retryable` (boolean, always present) in the error document, decided by one function of kind and detail | JDOC-SHAPE-25, UX-AGENT-09 | additive |
| J2 | Booleans and counts are always emitted, never omitted. 17 distinct optional boolean fields in `reports.json` (19 schema entries released, 4 new) become required. A field that really has three states becomes an enum. | JDOC-SHAPE-09 | additive; narrows IC-04 to non-boolean, non-count keys |
| J3 | `--format json` output carries no colour codes unless `--color always`. Today: 1114 ESC bytes for `ocx --format json version` on a terminal *(probed)*. | SEAM-23, JDOC-SHAPE-17 | behaviour fix |
| J4 | Digest values sit under `<role>_digest`. Fixes an inconsistency in our own list: `IndexFinding.stale.live` was renamed to `observed_digest` while `WriteOutcome.raced.live`, `SlotRow.expected`, `SlotRow.observed`, `IndexFinding.stale.committed` and `WriteOutcome.written.dropped` were kept. New rows: `expected_digest`, `observed_digest` (x2), `committed_digest`, `dropped_digests`. | FAM-VOC-15, R2 | 5 rows, released |
| J5 | Instants are whole seconds, UTC, `Z`. Today `about` and `version` emit 9 fraction digits. Applies to the fields already renamed to `built_at` and `committed_at`. State file `paused_until` becomes `pause_ends_at` (the report already says so). | JDOC-NAME-12, -13 | value format; 1 row |
| J6 | One ledger row per renamed report root, each root at exactly baseline + 1. 10 roots are at 2 already and must not go to 3. A key that keeps its name but changes meaning (the `identifier` shape, `status` values) gets a `semantic` ledger row. | JDOC-EVO-05, -06 | process |
| J7 | Reuse check: no final name may equal a key the same root had at v0.6.8 with another meaning. | JDOC-EVO-08 | one script |
| J8 | Consumers (ocx-mirror, ocx-sdk-python, rules_ocx) check `schema_version` and refuse an unknown one. | JDOC-EVO-13 | consumer repos |
| J9 | `self update` exits 75 with a report on stdout *(probed)*. Declare it `report_then_fail` in `cli.json`, or emit the error document. | JDOC-SHAPE-29 | declaration |
| J10 | Schemas of TOML documents carry no `null` (163 hits: config 69, config-v2 71, project 17, patch-v2 5, project-lock 1). One generator post-pass. | JSCH-10 | schema only |
| J11 | `reports.json` validates any instance today. Add the entry pointers or a root `anyOf`, plus a test that `null` and `{}` fail. | JSCH-22 | schema only |
| J12 | Unreleased schema ids `config-v2/v1.json` and `patch-v2/v1.json` become `config/v2.json` and `patch/v2.json` (one kind, two majors). Free now, frozen after the first publish. | JSCH-02 | file names, docs links |
| J13 | Open enums carry `x-extensible-enum: true` beside the existing `x-ocx-enum`. 0 of 42 enum nodes carry it; without it the shipped differ reads every added value as a break. | JDOC-EVO-16 | schema only |
| J14 | `tool-releases` comment on editor schemas, `minimum: 0` in place of `format: uint*` (80 hits), description coverage ratchet, `format: uri` on 14 URL keys. | JSCH-03, -11, -14, FAM-VOC-20 | schema only |
| J15 | Unreleased path keys take the rule's words: `env_paths` (was `env_files`), `toolchain_dir` (was `toolchain_tree`), `link_target_path`, `package_dir` in the launch record. Released accurate names stay (`tags_file`, `toolchain_bin`). `ConfigLayerOut.first_path` holds a list and is unreleased: rename to a plural. | JDOC-NAME-25, FAM-VOC-20, R3 | about 5 rows, unreleased |
| J16 | Data-keyed maps: the rule supports the ruled change to `items` and names 5 more maps (`platform_digests` in three types, `PushReport.annotations_written`, `StatusReport.package_settings`). Take the two that are not lock echoes; `platform_digests` echoes the `ocx.lock` key and stays (R10, R11). | JDOC-NAME-09 | 2 rows, second check in planning |

### 3. JSON: keep, with a recorded pin or exemption

| # | Kept | Rule it deviates from | Why |
|---|---|---|---|
| K1 | The one-pass hard rename of released report fields in 0.7.0, no dual emission | JDOC-EVO-08 (SHOULD) | Ruled (D4, R8). The MUST row, EVO-05, allows a break with bump and ledger row. Dual emission would need a second release, and 0.8 is fixes only. |
| K2 | The 11 `error.kind` values and 13 exit codes | JDOC-SHAPE-26 | The rule's `[error_kinds]` list is a map from a tool's own kinds to retry classes, not a list of required names (verifier correction). Write the map. |
| K3 | The execution record: camelCase envelope, string `schemaVersion`, millisecond `recordedAt` | JDOC-NAME-01, -12, JDOC-EVO-01 | Released in v0.6.8, deliberate (`execution_record.rs` pins the key set by test; the borrowed blocks keep another vocabulary's spelling), read by log shippers. The rule allows a grandfathered marker with one exemption. |
| K4 | `ocx.toml` keys `lazy-mode`, `lazy-report`, `no-patches` | JDOC-NAME-01, SEAM-03 | Present in the v0.6.8 golden; published keys stay (R11). |
| K5 | `kind` as a category field in 12 report types; `type` stays the union tag | FAM-VOC-16 (SHOULD) | All 15 tagged unions in `reports.json` already use `type`. A category field is not a union tag. |
| K6 | `package` as the declaring-package provenance field (8 types), `reference` (2 types) | FAM-VOC-14 term row | The row is an optional template row; R7 covers it. |
| K7 | `LockStatus.declaration_hash`, boolean `ShellStateReport.pinned` | FAM-VOC-03 term row | The first mirrors the `ocx.lock` key. The second is a boolean, not a digest; scope the term row. |
| K8 | `advisories` as the warnings list | JDOC-SHAPE-13 | Released, richer rows than `{code, message}`. |
| K9 | `x-ocx-enum`, `x-ocx-unknown-variant` extension keywords | JSCH-12 | Match the prefix rule already. |
| K10 | Status values and the removal of `dry_run` booleans | JDOC-SHAPE-02 | The rule allows a root `dry_run` boolean and does not require one. |

### 4. CLI: adopt

| # | Change | Rule | Cost |
|---|---|---|---|
| C1 | Root context flags work after the subcommand. Today `ocx version --format json` exits 64, "unexpected argument" *(probed)*. `--format`, `--json`, `--offline`, `--remote`, `--frozen`, `--quiet`, `--color`, `--log-level`, `--config` become clap-global. `--global` stays root-only because `-g` means `--group` below the root (ruled). | UX-AGENT-01, UX-CLI-12, SEAM-20 | additive |
| C2 | `ocx --version` and `-V` print `ocx 0.7.0`. Both exit 64 today *(probed)*. The `version` command stays. | UX-CLI-08 | additive |
| C3 | A command group with no subcommand exits 64, with the error document under `--format json`. Today exit 2, help on stderr, no document *(probed)*. Exit 2 is outside the frozen code table. | UX-CLI-03, UX-AGENT-03 | fix |
| C4 | Tombstones for removed spellings, checked before plugin lookup. Today `ocx run x` answers "if `ocx-run` is an official OCX plugin, install it" *(probed)*, and an `ocx-run` on `PATH` would run. 0.7.0 removed 3 commands, 5 long flags and 4 short letters since v0.6.8. Line: `error: 'run' was removed in 0.7.0`, then `help: use 'exec'`. | ARGS-CMD-17, ARGS-EVO-08 | new table in `cli.json` |
| C5 | Plugin lookup reads absolute `PATH` entries only; empty and relative entries are skipped. A planted `./ocx-zed` runs today with `PATH=.:$PATH`. | ARGS-CMD-23 | one function, one test |
| C6 | One warning line for a deprecated spelling: `warning: --verify is deprecated and will be removed in X.Y.Z; use --probe`, on stderr, also in JSON mode. | ARGS-EVO-06 | wording |
| C7 | A typo of a built-in command suggests the nearest built-in before the plugin hint. | UX-CLI-09, -10 | message only |
| C8 | `--json` together with `--format plain` exits 64. Today the later flag wins silently *(probed)*. | SEAM-20 | semantic ledger row |
| C9 | `index sign --expires-in-days <N>` (new in 0.7) becomes `--expires-in <DURATION>`, for example `30d`. | ARGS-VAL-18 | unreleased |
| C10 | `package exec` shows `-- <COMMAND>...` in its usage line (`last = true`). | ARGS-VAL-22 | help only |
| C11 | Positional ids are role words, plural when repeatable, the same on sibling commands: about 8 more ids beside the 3 already planned (`input` on `import`, `dir` on `index sign`, `path` on `shell allow`). Nobody types an id. | ARGS-CMD-03 | `cli.json` ids |
| C12 | `cli.json` gains `value_name`, command aliases, `stability`, `deprecated` and the config key of each flag. Without them the shipped lint cannot read the dump (235 of 401 raw findings were artefacts of the missing value name). | FAM-GATE-01, ARGS-EVO-15 | additive |
| C13 | Config dumps redact URL userinfo and query. `config why` printed a mirror URL's `?token=` value in the measurement run. Header values are redacted already. | SEAM-15 | fix, needs a reproduction test first |
| C14 | The stability level is spelled `experimental`, with the help prefix `(experimental)`, in place of `preview`. Same mechanism, the rule set's word, nothing shipped yet. | ARGS-EVO-15 | wording |
| C15 | The stability policy lives in one `stability.md`: the release line, the window length, the pending-work exit code, each pin from section 5. The website policy page is generated from it or is it. | ARGS-EVO-10 | docs |
| C16 | The "bare hard break with a changelog line" wording in `AGENTS.md` gains the rule's conditions for a removed argv spelling: tombstone, registry row, repository sweep. | ARGS-EVO-09 | AI config |

Additive, may follow in 0.7.x: `--no-offline`, `--no-frozen`, `--no-remote`, `--no-quiet`
(SEAM-13); `[env: OCX_X]` tags in help (SEAM-16); countable `-v` (FAM-VOC-05); `--limit`
and `--cursor` on `index catalog` and `index list` (UX-AGENT-06), on the condition
recorded now that no default limit is ever introduced.

### 5. CLI: keep, with a recorded pin or exemption

| # | Kept | Rule it deviates from | Why |
|---|---|---|---|
| P1 | `package create --threads` with `-j` | FAM-VOC-03 (synonym of `--jobs`) | Root `--jobs` is concurrent pulls; `--threads` is compression threads. One name would then mean two things (FAM-VOC-02). |
| P2 | Short letters `-f`, `-i`, `-l`, `-g` (two meanings), `-r`, `-p`, `-m`, `-s`, `-d` | FAM-VOC-04b, -06, -25 | All released. Each gets a registry row with its reason. |
| P3 | `--frozen` and `OCX_FROZEN` with OCX's meaning (tags resolve from the local index) | FAM-VOC-09 | Released; the help line states the difference from Cargo. |
| P4 | Env names from the flag name, not the config key path: `OCX_DEFAULT_REGISTRY`, `OCX_CONSENT_PATHS` and about 10 more | SEAM-01, -02 | Released, IC-13. 76 of the 88 hits are foreign variables (`http_proxy`, `NO_COLOR`) that only need listing. |
| P5 | `patch freeze`, `index catalog` | ARGS-CMD-06 | Released verbs; `catalog` is the OCI term. |
| P6 | Switch sets (`--candidate`, `--current`), optional-value flags (`--shell`, `--ci`), comma lists | ARGS-VAL-07, -11, -13 | Released grammar; the rows bind new flags. |
| P7 | `--no-tty` where the rule says `--no-input`; 8 orphan `--no-*` switches | FAM-VOC-23, ARGS-VAL-04 | Released; list them once. |
| P8 | `deprecated.rs` plus `cli.json` `deprecated` and `retired` as the registry, not `retirements.toml` | ARGS-EVO-07 | Same content, already enforced by `test_deprecated_spellings.py`. |
| P9 | `--export-file`, `--index`, `--index-repo`, `--junit`, `package test --output`, `OCX_TOOLCHAIN_PINNED`, `OCX_AUTH_{REGISTRY}_USER` | FAM-VOC-12, SEAM-01 | Ruled (R9). |

### 6. Owner rulings (answered 2026-12-12)

Ruled: (1) the alias is removed at 1.0; (2) an invalid environment value exits 78;
(3) an exact missing name exits 79; (4) every `--check` gets one new dedicated
pending-work code; (5) `size` for OCI rows, `_bytes` otherwise, so `written_size` becomes
`written_bytes`; (6) the Rust gate stays and the shipped scripts run as a second lint
lane. The questions as asked:

1. **Life of a deprecated alias.** The earlier ruling was removal in 0.8.0. The rule set's default is two
   minor releases and 120 days, and the release line says 0.8 takes fixes only, so a
   removal in 0.8.0 is a break inside the hardening release.
2. **Invalid environment values.** `OCX_QUIET=banana` is ignored and the command exits 0
   *(probed)*; about 150 variables behave so. The rule (SEAM-05, MUST) wants exit 78.
   After the freeze this can no longer be tightened.
3. **Exact missing name on a list command.** `ocx index list nosuch/pkg` exits 0 with an
   empty tag list and a warning *(probed)*. The rule (JDOC-SHAPE-12, MUST) wants a
   `not_found` error and exit 79. A filter with no match stays exit 0.
4. **Pending-work exit code of `--check`.** `lock --check`, `update --check` and
   `upgrade --check` exit 65, which is also the data-error code; the other `--check`
   commands exit 0. The rule (ARGS-CMD-15, MUST) wants one code that no error uses, on
   every `--check`. Free numbers: 66 to 68, 70 to 73, 76, 88 and above.
5. **Byte sizes.** The rule's default is `_bytes`, never `size`. Released: `size` on four
   types (the OCI descriptor's word) and `carrier_bytes` on one. New: `written_size`.
6. **The gate and the rule files (G4, G5).** The Rust gate equals the rule set's gate in
   meaning and is stronger on baseline rotation. The shipped scripts check about 100 more
   rule rows (flag grammar, verbs, short letters, the env seam, key naming) and need a
   `vocabulary.toml` registry.

### 7. Effect on the rename list (192 rows before this review)

- Overturned by the rule sets: none.
- Added: 5 digest rows (J4), about 5 unreleased path rows (J15), 1 state-file row (J5),
  2 map rows (J16), 1 flag (C9), about 8 positional ids (C11), the level word (C14).
- Reverted to the rule's word: `toolchain_tree` to `toolchain_dir`, `env_files` to
  `env_paths`.
- Ruling 5: 1 row, `written_size` to `written_bytes` (unreleased, two report types).
- Refuted flips, no change: `ListingSummary.total_count` and `candidate_counts` stay.

### 8. Consequence for goals G4 and G5

- **G4, rules for JSON design.** The installed skills (`json-documents`, `cli-arguments`,
  `ux-agent-interfaces`, `ux-cli`) cover the general rules. What OCX still has to write
  is small: the registry (`vocabulary.toml`), the pins and exemptions of sections 3 and 5,
  and the glossary link. Three project rules contradict the rule sets and need one
  sentence each: IC-08 (`size`), IC-15 (open-enum marker), IC-04 (booleans and counts).
  No project rule covers verbs, operands, `--check` or plugin dispatch today.
- **G5, compatibility tests.** Still missing from the earlier finding: baselines for the
  persisted and input documents (FAM-GATE-14), now with a reader class per document.
  New: 50 of 63 report-emitting leaves have no case for success, usage error, not found
  and empty result (FAM-GATE-08); the conformance corpus has to be captured again after
  the rename pass; a check that the baseline changes only in a rotation commit; a
  `KNOWN-MISSES.md` beside the baseline.

### 9. Not checked

- The readers used three different binaries (installed 0.6.8, a debug build of
  2026-12-09, `test/bin/ocx` of 2026-12-05). Only the seven probed facts are confirmed on
  one binary; that binary is one `ocx_cli` commit behind HEAD.
- `check-jsonschema` did not run (not in the offline cache).
- No deprecated spelling exists at HEAD, so the warning line and tombstone rows could not
  be exercised.
- IC-01 to IC-22 were not mapped row by row to the rule sets; three conflicts were found
  in passing.
- The consumer repositories were not read for `schema_version` checks.
- The redaction finding (C13) rests on one measurement run and was not reproduced.
- The rows added in section 7 had one pass and no second check.

