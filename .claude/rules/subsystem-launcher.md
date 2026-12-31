---
paths:
  - crates/ocx_shim/**
  - crates/ocx_launch/**
---

# Launcher Subsystem

Launcher = the one native program every generated `l/NAME` and `p/<HEX16>/e/NAME` entry runs (`crates/ocx_shim`). Reads a `NAME.launch` record, builds environment, starts command. `crates/ocx_launch` holds what launcher and `ocx` share: record types and decoder, command lookup, template core, environment apply functions. Blob size is a hard budget; most rules below follow from it.

## Size budget

Every committed launcher blob stays at or under 640 KiB: `SHIM_SIZE_BUDGET = 655,360` bytes in `crates/ocx_store/src/shim.rs`.

- `ocx_store` unit tests assert every blob against the constant.
- `.github/workflows/launcher-build.yml` ("Validate committed shim blob") greps the constant and checks blob size on each of six targets.
- `scripts/launcher_blob_check.sh` is in that workflow's watched set.

A change adding code or a dependency to `ocx_shim` or `ocx_launch` measures first. Build with `task rust:shim:build TARGET=<triple>` for `x86_64-pc-windows-gnullvm` (largest) and `x86_64-unknown-linux-musl`; record bytes against budget. Projected size above budget stops the change. Never state a size you did not measure; toolchain unavailable → say "not run", CI build is the measurement.

## Allowed dependencies

| Crate | Where | Why |
|---|---|---|
| `serde`, `serde_json` | `ocx_launch`, `ocx_shim` | Record decode |
| `which` | `ocx_launch` | The one command lookup, shared with `ocx exec` |
| `libc` | `ocx_shim`, Unix only | `O_NONBLOCK` on the record open |
| `windows-sys`, `dunce` | `ocx_shim`, Windows only | `CreateProcessW`, path normalisation |
| `schemars` | `ocx_launch`, behind feature `schema` | Published report schema; `ocx_package` enables it for cargo, Bazel builds `//crates/ocx_launch` with it |

Nothing else enters either crate without the measurement above and a reason `which` or `serde` cannot serve. No async runtime, logging crate, regex, HTTP, `clap`. Cargo's `-p ocx_shim` build never links `schemars`; committed blobs are those cargo builds. Bazel's `ocx_shim` target links it (`schema` on); the 640 KiB budget binds committed blobs, not that target.

## Boundaries

- **No `ocx_*` edge in `ocx_launch`.** It sits below every `ocx_*` crate that links it; `scripts/crate_map.toml` is the edge table, `workspace_structure` enforces it. Anything needing `ocx_config`, `ocx_package` or `ocx_store` types stays in the caller.
- **No logging in the launcher.** No logging channel: errors are an exit code and one line on stderr. Behaviour `ocx exec` reports through a log warning (the fallback warning of `resolve_test_command`) is not reproduced.
- **The composer decides, the launcher replays.** Which packages and variables apply, and order, is fixed when the record is written. Launcher never re-derives package content, visibility or order. The one launch-time decision is `settle_defaults` over `default` rows, which the record keeps raw.

## Lookup

`ocx_launch::lookup::resolve_command` is the single command lookup for `ocx exec` and the launcher. Takes `PATH`, `PATHEXT`, current directory and excluded directories as explicit inputs; never reads the process environment.

- Command containing a separator: tested as given, against the current directory.
- Empty `PATH` entries skipped (CWE-426).
- Relative `PATH` entries and `~` resolve the way `which` resolves them, as `ocx exec` always did. Tests pin both; do not "fix" either in one caller only.
- Excluded directories skipped; on Windows case and separators folded.
- Unix accepts a regular file with the execute bit. Windows tries, per `PATH` directory, each extension of the given `PATHEXT`, then the bare name (`resolve_windows`); a name already ending in a given extension is the only candidate. Never reads the process `PATHEXT`: `which` appends it on Windows, so no candidate may come from `which`'s own extension list, or launcher (child `PATHEXT`) and `ocx exec` disagree. A `PATHEXT` entry holding `/`, `\`, `:` or `..` is dropped, so no candidate leaves the searched directory.
- Trampoline predicate (candidate with sibling `NAME.launch` record) is part of the lookup crate; every caller applies it: a launcher never loops through another launcher on `PATH`. Lookup exposes the sibling record's kind once.
- `l/NAME` lookup refuses a sibling record of kind `direct` (exit 65) unless its directory is `<root>/<entrypoints_dir>` of a package in the same record: another vendored set's launcher is refused, the set's own entry point accepted. An `e/` lookup and every `ocx` caller refuse `toolchain` records only.
- An answer whose sibling record is the running launcher's own record is refused (78); a hard-linked copy of the same file with another record is not.
- Direct path counts `__OCX_LAUNCHER_DEPTH` like home launchers: reads inherited value, refuses at 32 or more with 78, passes value plus one to the child. A loop mixing home and vendored launchers shares one counter.

## Record invariants

Record = wire contract between `ocx` (writer) and launcher (reader). Shape and `validate` live in `ocx_launch::launch`.

- At most 1 MiB (`MAX_RECORD_BYTES`); `type` first; `deny_unknown_fields` on every struct.
- `SCHEMA_VERSION` changes only with a read path that keeps already-published records resolving.
- `validate` refuses a record the writer must not produce (exit 65 in `ocx`) and one the launcher must not run (exit 78): invalid keys, a `self`, `content_dir` or `entrypoints_dir` that is not a relative path, an empty or NUL-bearing `command`, a duplicate `pinned_identifier` in `packages`, a duplicate `entrypoints_dir`, the target's `PATH` list separator in `content_dir` or `entrypoints_dir`, an `env` or `entrypoints` row naming an unlisted package, `env` rows not grouped in `packages` order, a value or argument the template scan rejects, a `${deps.NAME.installPath}` with no such dependency, any `${self.env.*}` (writer expands it), NUL in any string.
- Shared rows (`EnvVarAttribution`, `NameAttribution`) serve report and record. `package` and `EnvVarAttribution.value` are `Option` in the type to keep the report's shape; `validate` refuses their absence in a record. `value` stays out of the published schema until the report publishes it.
- One kind type: `ocx_launch::ApplyKind` carries the published `ModifierKind` schema (name and doc text); `ocx_package` re-exports it as `ModifierKind`. Never add a second type with that schema name; the reports golden would gain a second `$def`.
- Never edit a launcher directory an older `ocx` published. Launcher files are built complete in a staging directory and published with one rename or link switch.

## Depth and recorded `ocx`

- One depth rule, `ocx_launch::depth` (`__OCX_LAUNCHER_DEPTH`, limit 32), for launchers and for OCX handing over to another version. No second limit or parser.
- A launcher records `current` in `$OCX_HOME`, else the installed OCX, else the running file (`trampoline_ocx_binary`). Never a project's chosen version: an update and a clean remove it, and the launcher stays.

## Tests

- Lookup table, template table, record round-trip and refusal cases live in `ocx_launch`; run on host.
- Windows-only behaviour (`CreateProcessW`, batch refusal) is proven in CI (`acceptance-windows`), not on a Linux host. Shim workflow → [subsystem-ci.md](./subsystem-ci.md).
- A change to a launcher input re-cuts the blobs through the workflow; blobs, `RECORDED_SHA256` and `shim_inputs.sha256` are generated, never hand-edited.

## See Also

[adr_unified_launcher.md](../artifacts/adr_unified_launcher.md), [subsystem-package-manager.md](./subsystem-package-manager.md) (launcher writer and wire ABI), [subsystem-ci.md](./subsystem-ci.md), [arch-principles.md](./arch-principles.md).
