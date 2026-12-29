---
paths:
  - crates/ocx_cli/src/**
---

# CLI Help & Command Documentation

Help text a user reads from `ocx --help`, `ocx <command> --help`, `ocx <command> <subcommand> --help`. Always applies to CLI work.

clap derive turns `///` into help: **first paragraph** = SHORT help (`Command::about` / `Arg::help`, parent listings, completion tooltips); after a **blank line**, whole comment = LONG help (`Command::long_about` / `Arg::long_help`, rendered by `--help`). Help is a **user-facing product surface**, not design history.

Siblings: `quality-rust.md` (two-register comment model), `subsystem-cli.md` (CLI architecture + command taxonomy).

---

## The One Rule

> **`///` on a clap surface states the user contract. Nothing else.**

What it does, how to invoke, what input, when it fails. Only audience = user who never read the codebase. A sentence that only makes sense after reading an ADR, handshake or commit does not belong.

---

## Two-Tier Help (mirrors clap)

| Tier | Source | Surface | Content |
|------|--------|---------|---------|
| **Short** | first paragraph -> `about` / `help` | `--help` listings, completion tooltips | One imperative line: *what it does*. <= ~70 chars. No trailing period (clap strips it; keeps `...`). |
| **Long** | after blank line -> `long_about` / `long_help` | `<cmd> --help`, `<flag>` detail | Complete US-English sentences: what it does, important flags, failure modes / exit codes, docs-site link for depth. |

- **Lead with the action.** "Compose and print the toolchain environment." not "This command is responsible for composing...".
- **Link out for depth.** Max one or two inline examples; heavy examples and narrative live on the website. Deep-link the page/anchor (model: `crates/ocx_cli/src/options/content_path.rs` -> `https://ocx.sh/docs/reference/command-line#path-resolution`).
- **Flags state their default.** The variable and the config key that set a flag are generated tags (`[env: OCX_REMOTE]`, `[config: records.dir]`, the env tag first) appended to the first paragraph of the help and the long help from the variable table and the config key table; never type them or a sentence that only restates them. The ~70 character limit counts the sentence before the tags. Prose that states behaviour (a list separator, which source wins) stays.
- **Stability prefix.** An experimental command's short help starts with `(experimental)`, kept equal to the table in `command/stability.rs`; the prefix counts toward the ~70 character limit. An internal command takes no prefix: it is labelled in `cli.json` only. A renamed spelling is hidden. A flag that ends with the older format it selects (an `EndingFlag` row) stays visible, and its short help starts with `(deprecated)`. No runtime gate exists: the level is a label.

## Applies to every clap surface

Same standard for all four:

1. **Root command** (`Cli`).
2. **Subcommand variants** (`///` on each `Command` / group-enum variant; clap renders it as that subcommand's `about`).
3. **Command-group dispatchers** (enum behind `ocx package`, `ocx self`, ...).
4. **Arguments, flags, possible-values.**

> **Render-source gotcha.** Variant `Foo(FooArgs)`: clap renders the **variant** doc as the subcommand's about and each `FooArgs` field as an arg. `FooArgs`'s own top-level `///` is **orphaned** (rustdoc only) *unless the variant has no doc*; then clap falls back to it. Put the description on the surface clap renders, and **confirm with `--help`**. The `Cli::command()` tree walked by `app::tests::cli_help_text_is_ascii` is the authoritative definition of "clap-facing."

---

## Forbidden in clap-facing help (Block-tier)

Provenance and implementation rationale belong in `//` comments, `//!` module docs or ADRs, never in user-visible text. No:

- **Section / clause references** — `handshake §3`, `section 3`, clause labels (`C1`, `C5`), `per the amended ...`.
- **ADR / spec / code-path references** — `adr_*.md`, `app::plugin_dispatch`, RFC/spec numbers, `[Self::build_api]` rustdoc links (raw bracket noise in `--help`).
- **Dates and build timestamps** — `amended 2026-05-19`, `..._20260514120000`. Use digit-free placeholder (`<YYYYMMDDhhmmss>`) in format examples.
- **Migration history** — "former root commands moved here", "deleted (handshake §7)", "formerly ...". Describe the present contract; the past is the changelog's.
- **Implementation jargon** — "backend-first", "walk-order chain blob digests", "OCX is a backend tool". Say what the user gets, in their words.
- **Incorrect statements of behavior** — help contradicting reality (e.g. claiming a JSON default when default is plain). Stale help = Block-tier bug.

---

## Anti-Patterns (Tiered)

### Block (must fix before merge)
- Any forbidden item above in a **clap-rendered** string.
- Non-ASCII byte in help (Windows PowerShell 5.1 decodes captured completion/`--help` streams under the console codepage and mojibakes it). Use `->` for arrow, `-` for em-dash, `...` for ellipsis.

### Warn (should fix)
- Implementation rationale or internal jargon in `///` where a user sentence belongs.
- `long_about` dumping full narrative the website should own.
- Example flood (> 2 inline examples); move the rest to the website.
- Tautological help restating the name (`/// The format` on `--format`).
- Abbreviated flag names / value placeholders; prefer full words, hyphen-separated (identifier rule in `quality-rust.md`).
- `-file`/`-path` suffix on a flag that reads input. Name a flag for the thing it denotes (`--metadata`, `--readme`, `--logo`, `--script`), never suffixed `-file`/`-path`. Suffix reserved for a flag that **writes to** a file (output sink), e.g. `--export-file`.

### Suggest (improvement)
- Missing docs deep-link for a behavior-rich command.
- Missing default / env-var note on a resolution-affecting flag.
- Short help > ~70 chars (won't fit a one-line listing).

---

## Automated Enforcement

Gates run in `task verify`; new CLI surfaces covered automatically (guards walk built `Cli::command()` tree):

| Gate | Asserts |
|------|---------|
| `app::tests::cli_definition_is_valid` | clap structural invariants (tree builds). |
| `app::tests::cli_help_text_is_ascii` | every clap-rendered string is ASCII. |
| `app::tests::cli_help_text_has_no_internal_references` | no `§` / `handshake` / `adr_` / `amended` / ISO-date / 8+-digit timestamp in help. |
| `help_surface::tags_*` (`every_flag_bound_to_a_variable_carries_the_env_tag`, `every_config_key_row_tags_each_flag_it_names`, `a_flag_without_a_variable_or_key_carries_no_tag`) | every flag with a public `OCX_` variable or a config key row carries its tag; a flag with neither carries none; the short help stays the first paragraph of the long help. |
| `test/tests/test_completion_ascii.py` | generated completion + `self activate` output bytes are ASCII. |

Guards backstop unambiguous markers only; apply this rule by hand. Spelled-out `section N`, jargon and stale facts are too generic to detect; catch in review.

---

## See Also

- `quality-rust.md` — Comment Quality / two-register model (`///` contract vs `//` rationale).
- `subsystem-cli.md` / `subsystem-cli-commands.md` — CLI architecture, command taxonomy, per-command docs at `website/src/content/docs/reference/command-line/` (generated from this help by `task website:reference:generate`; where depth lives).
- `docs-style.md` — website narrative style (target for detail trimmed from help).
- `quality-core.md` — severity tiers.
