---
paths:
  - crates/ocx_cli/src/api/**
  - crates/ocx_cli/src/command/**
---

# CLI API Data Layer Patterns

> **Authority:** `.claude/artifacts/handshake_toolchain_cli.md` (signed 2026-05-16; §3 format decision **amended 2026-05-19**). Output format is a **context-only concern**: every command, `ocx env` and `ocx package env` included, reports through the shared context `Api`. Format = root `--format` / `--json` resolved by `options::Format::mode()` (default `Plain`) at the single `ContextOptions` → `Api::new` site (`app/context_options.rs`). No subcommand declares its own `--format` or builds its own `Api`. No env-specific JSON default.

Standards for `ocx_cli` API reporting layer (`api/data/`, `api.rs`). Consistent output across all commands.

## Data Type Structure

Every file in `api/data/`:

1. **Doc comments** on all public types: one summary line of what the report represents. Do not restate plain columns (static `print_table` headers say them) or JSON shape (schema golden pins it). Add a format sentence only for what neither shows, such as an omitted column or a JSON key that differs from its plain header. [code-docs.md](./code-docs.md) governs length.
2. **`new()` constructor** (or named constructors for polymorphic types)
3. **`Printable` impl** with single `print_table` call, no conditional empty-checks, no multiple tables
4. **Static `&str` headers** in `print_table`, never `format!()` for dynamic headers; add data columns instead

Reference impls: `api/data/paths.rs`, `api/data/env.rs`.

## Output architecture: three structs, two streams (Block-tier)

OCX = **backend tool** (`product-context.md`: automation-first). Output split across three `ocx_console` structs.

| Struct | Stream | Role |
|--------|--------|------|
| **`Printer`** | none | Bare write primitive: `out`/`out_line`/`err`/`err_line` |
| **`DataInterface`** | stdout | Machine data only: `print_json` / `print_table` / `print_tree` / `print_hint` / `print_steps` |
| **`UserInterface`** | stderr | Human diagnostics + interactive input |

`Context` exposes `data()` (→ `Api::report` for `Printable`) and `ui()`.

### Channel rules

- **Data → stdout, `DataInterface` only.** `--format json` = one JSON document; `--format plain` = TSV/aligned table, or nothing for action commands with no payload. Never interleave human text on stdout.
- **Diagnostics → `UserInterface` (`status` / `status_break` / `warn` / `success`).** Environment-adaptive routing decided once inside `UserInterface`, never at call site.
- **Errors → typed error, never `eprintln!`.** `main.rs` is the single boundary.
- **Interactive input → `UserInterface::prompt_line` / `prompt_secret`.** Both return `Err(Unsupported)` when non-interactive.

**Known exception:** `direnv export` emits `# ocx: …` shell-comment lines into the shell-eval stream by design. Keep the `# ocx:` prefix so they stay inert when sourced.

**Known exception:** `emit_lines` in `conventions.rs` emits eval-safe shell-export lines to stdout and `# ocx:` prefixed diagnostics to stderr using raw `println!` / `eprintln!`. Deliberate: it is the eval-safe channel for `ocx env --shell`, `ocx package env --shell`, `ocx direnv export`; `DataInterface` is not guaranteed to produce sourceable output. Same class as the `direnv export` exception.

**Deleted exception:** `shell hook` / `shell env` emit paths are deleted. `emit_lines(shell, &[Entry])` is the single emit path for all eval-safe shell output.

**Known exception:** `export_ci` in `conventions.rs` (`--ci[=PROVIDER]` on `ocx env` / `ocx package env`) writes outside the `Api`, through `ocx_shell::ci::CiFlavor::export`: appends to the CI runner's files (`$GITHUB_ENV`/`$GITHUB_PATH`) or writes JSON-lines to `--export-file` / stdout. Sibling to `emit_lines`: destination is a CI persistence channel with a provider-defined wire format, not a `DataInterface` table/JSON document. Library half already does file I/O (GitHub flavor); GitLab writer is injectable so tests never touch real stdout/disk. ADR `adr_ci_env_export_flag.md`.

**Known exception:** `api/junit.rs` (`ocx package test --junit`) writes outside the `Api`, in addition to the ordinary JSON envelope on stdout, never through `Api::report`. Sibling to `export_ci`: CI persistence channel with a provider-defined wire format (GitLab `artifacts:reports:junit`, GitHub test-reporter actions). Built from `command/package_test.rs`.

## `emit_lines` helper

`conventions.rs` `emit_lines(shell: Shell, entries: &[Entry])` is consumed by `ocx env` (toolchain-tier), `ocx package env` (OCI-tier), `ocx direnv export` (stateless). Wraps `ocx_shell::shell::Shell::export_path` / `export_constant`. Do not inline the emit loop; delegate.

## Format authority

Default `Plain` for **all** commands, no exceptions (handshake §3 amended 2026-05-19):
- Explicit `--format json` (or `--json`) → JSON; one `--format` definition (`options::Format`, flattened once), global, so it also parses after the subcommand; a subcommand never declares its own
- JSON output holds no ANSI escape unless `--color always` (`ContextOptions::build_api`, `context_options.rs`)
- `ocx env` / `ocx package env` carry **no subcommand `--format`**, build **no local `Api`**; they report through `context.api()` like every command
- `--shell[=NAME]` is orthogonal: the only eval-safe form, unaffected by `--format`

## Semantic intent, not display attributes (Block-tier)

Callers declare **what a line means**, never **how it looks**. JSON colour is decided in `build_api`, never in a `Printable`. Raw ANSI or manual `if color {…}` **must not** appear in `command/*.rs` or `Printable` impls.

- Right: `context.ui().success("Login succeeded")`.
- Wrong: `println!("{}", console::style("Login succeeded").green().bold())`.

**Known exception:** `command/about.rs::print_logo`: inline styling tolerated there, not copied elsewhere.

## Single-Table Rule

Each `Printable::print_plain()` produces exactly one table. Multiple dimensions → columns, not separate tables.

## Plain-Mode Column Budget

Plain is the **default** format, so every user sees it on every invocation. Plain = human channel; JSON = machine contract. `print_table` pads to the widest cell and **never truncates** (`data_interface.rs`), so one wide cell widens the header too.

1. **No unbounded cell.** A `Vec` never renders as a joined list. Render `len()`, or one row per value when values are short and human-typed (`api/data/tag.rs` is the exemplar).
2. **Digests are earned.** A full `sha256:<64hex>` (71 cols) appears at most once per view, only where it *is* the answer. Elsewhere: `Identifier::without_digest()` or a 12-hex short digest.
3. **No constant, no derivable column.** A column whose every value is the same string, or is recoverable from another column on the same row, is noise.
4. **Result data only.** Receipts and steps-along-the-way are diagnostics → stderr via `context.ui()`.
5. **Budget: ≤5 columns, widest realistic row ≤120 cols.** "Realistic" = worst case the command can actually produce, not the happy path.
6. **Plain-only.** Never changes a JSON key, shape, or value. Check the inverse too: a field in JSON but absent from plain may be exactly what the user ran the command for.

**Structural fix.** Recurring cause: pre-formatting into `String` at the call site (`DryRunEntry::new(id.to_string(), …)`). Then the report struct holds the **typed** value so `Serialize` emits the full pinned form while `print_plain` renders the short one. Verify the typed value's `Serialize` is byte-identical to the string it replaced before landing.

## Report Actual Results

Commands report what happened, not echo input.

- **Task return values drive report.** Task can be no-op → return type must encode this.
- **Never build report data from `self.packages` (CLI args) alone.**
- **Preserve input order.** `_all` methods return results in same order as input slice.

## Typed Enums Over Strings

Status values, category tags, bounded sets = enums with `Display` and `Serialize` impls.

## JSON Serialization

- Types using `HashMap` with `#[serde(flatten)]` produce keyed objects nested under a named field, not the top level.
- Full style guide, lints, sync obligations: [subsystem-interface-contract.md](./subsystem-interface-contract.md).

## Adding a New Report Type

1. Create `api/data/{name}.rs` with struct + doc comments + `Printable` impl (`SCHEMA_VERSION`, `ROOT`, `print_plain`)
2. Add `pub mod {name};` to `api/data.rs`
3. Register in `visit_report_roots` in `api.rs`
4. Call `context.api().report(&data)` from `command/{name}.rs` with data built from task results

## Project-Tier Commands: `Exec` Pattern

`command/toolchain_exec.rs` (`ToolchainExec`) follows `struct + execute(&self, context)` but diverges from the `Printable` / `api/data/` path: never calls `context.api().report()` because execution diverges via `launch::exec`. No structured output to emit from parent.

## `ocx env` / `ocx package env` Command Pattern

`command/toolchain_env.rs` = toolchain-tier composed env (`ocx [--global] env`); `command/env.rs` = OCI-tier per-package (`ocx package env`). Both:
1. Resolve entries (toolchain: `load_project_with_lock` / global resolver → `compose_tool_set` / `resolve_env`; package: `find_or_install_all` → `resolve_env`)
2. Resolve `--ci` early via `resolve_ci_arg` (bare-flag autodetect failure surfaces before slow entry resolution); `--ci` ⟂ `--shell` (clap `conflicts_with`)
3. `--ci=<provider>`: `export_ci(provider, export_file, &entries)`, CI sink, persists for later steps (outside the `Api`, see "Known exception")
4. `--shell[=NAME]`: `emit_lines(shell, &entries)`, eval-safe, the only sourceable form
5. Default (no `--ci`/`--shell`): `context.api().report(&env_data)`; format is the context concern. **No subcommand `--format`, no local `Api`, no JSON default.**

`toolchain_env.rs` never reads `ocx.toml` directly; goes through the project resolution path via `Context`.

## Attribution Envelope Shapes: Two Names, One Concept

`EnvVars` (`api/data/env.rs`) and `SurfaceOut` (`api/data/package_inspect.rs`) both carry an `integrations` array attributing declared vendor-namespaced blocks to the declaring package, with **two different wire shapes**. Never conflate them:

- **Flat envelope** (`ocx env` / `ocx package env`): `IntegrationAttribution { namespace, package, payload }`, payload-carrying sibling of `BinaryAttribution`. `payload` = interpolated `serde_json::Value`; key order fixed (`namespace`, `package`, `payload`).
- **Closure envelope** (`ocx package inspect --closure`): `SurfaceOut.integrations: Vec<NamespaceAttribution>`, a dedicated type, NOT a reuse of `BinaryAttribution`. `NamespaceAttribution { namespace, package }` = payload-free sibling of `IntegrationAttribution`: same `namespace` key, same `Option<String>` `package`, no `payload` (closure node not installed; `${self.installPath}` has no concrete payload yet). `binaries` and `entrypoints` on the SAME `SurfaceOut` keep `BinaryAttribution` and its `name` key. Deliberate: `name`/`BinaryAttribution` = PATH-resolving claim, `namespace`/`NamespaceAttribution` = keyed payload declaration; separate shapes stop a consumer's `select(.namespace=="…")` filter matching a binary row by accident.

`integration_attributions` (`api/data/env.rs`) projects admitted-set pairs into the flat shape; same pattern as `binaries`/`entrypoints`. See `adr_package_integrations.md` C-014/C-016.

`app/project_context.rs` provides `load_project_with_lock`, the shared prologue consumed by `pull.rs`, `toolchain_exec.rs`, `toolchain_env.rs` and other project-tier commands.
