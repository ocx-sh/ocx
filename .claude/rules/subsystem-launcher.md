---
paths:
  - crates/ocx_shim/**
  - crates/ocx_launch/**
---

# Launcher Subsystem

The launcher is the one native program every generated `l/NAME` and `p/<HEX16>/e/NAME` entry runs (`crates/ocx_shim`). It reads a `NAME.launch` record, builds the environment and starts the command. `crates/ocx_launch` holds what the launcher and `ocx` share: the record types and decoder, the command lookup, the template core and the environment apply functions. The size of the launcher blob is a hard budget, and most rules below follow from it.

## Size budget

Every committed launcher blob stays at or under 640 KiB: `SHIM_SIZE_BUDGET = 655,360` bytes in `crates/ocx_store/src/shim.rs`.

- The `ocx_store` unit tests assert every blob against the constant.
- `.github/workflows/build-windows-shims.yml` ("Validate committed shim blob") reads the constant with grep and checks the blob size on each of the six targets.
- `scripts/launcher_blob_check.sh` is part of the watched set of that workflow.

A change that adds code or a dependency to `ocx_shim` or `ocx_launch` measures first. Build the blob with `task rust:shim:build TARGET=<triple>` for `x86_64-pc-windows-gnullvm` (the largest) and `x86_64-unknown-linux-musl`, and record the bytes against the budget. A projected size above the budget stops the change. Never state a size you did not measure; when the toolchain is unavailable, say "not run" and let the CI build be the measurement.

## Allowed dependencies

| Crate | Where | Why |
|---|---|---|
| `serde`, `serde_json` | `ocx_launch`, `ocx_shim` | Record decode |
| `which` | `ocx_launch` | The one command lookup, shared with `ocx exec` |
| `libc` | `ocx_shim`, Unix only | `O_NONBLOCK` on the record open |
| `windows-sys`, `dunce` | `ocx_shim`, Windows only | `CreateProcessW`, path normalisation |
| `schemars` | `ocx_launch`, behind feature `schema` | Published report schema; `ocx_package` enables it for cargo, and Bazel builds `//crates/ocx_launch` with it |

Nothing else enters either crate without the measurement above and a reason that `which` or `serde` cannot serve. No async runtime, no logging crate, no regex, no HTTP, no `clap`. Cargo's `-p ocx_shim` launcher build never links `schemars`, and the committed blobs are those cargo builds. Bazel builds `//crates/ocx_launch` with `schema` on, so Bazel's `ocx_shim` target links it; the 640 KiB budget binds the committed blobs, not that target.

## Boundaries

- **No `ocx_*` edge in `ocx_launch`.** It sits below every `ocx_*` crate that links it; `scripts/crate_map.toml` is the edge table and `workspace_structure` enforces it. Anything that needs `ocx_config`, `ocx_package` or `ocx_store` types stays in the caller.
- **No logging in the launcher.** It has no logging channel: errors are an exit code and one line on stderr. Behaviour that `ocx exec` reports through a log warning (the fallback warning of `resolve_test_command`) is not reproduced.
- **The composer decides, the launcher replays.** Which packages and variables apply, and in which order, is fixed when the record is written. The launcher never re-derives package content, visibility or order.

## Lookup

`ocx_launch::lookup::resolve_command` is the single command lookup for `ocx exec` and the launcher. It takes `PATH`, `PATHEXT`, the current directory and excluded directories as explicit inputs and never reads the process environment.

- A command containing a separator is tested as given, against the current directory.
- Empty `PATH` entries are skipped (CWE-426).
- Relative `PATH` entries and `~` are resolved the way `which` resolves them, which is what `ocx exec` has always done. Tests pin both; do not "fix" either in one caller only.
- Excluded directories are skipped; on Windows case and separators are folded.
- Unix accepts a regular file with the execute bit. Windows tries, per `PATH` directory, each extension of the given `PATHEXT`, then the bare name (`resolve_windows`); a name that already ends in one of the given extensions is the only candidate. It never reads the process `PATHEXT`: `which` appends it on Windows, so no candidate may come from `which`'s own extension list, or the launcher (child `PATHEXT`) and `ocx exec` disagree. A `PATHEXT` entry holding `/`, `\`, `:` or `..` is dropped, so no candidate leaves the directory being searched.
- The trampoline predicate (a candidate with a sibling `NAME.launch` record) is part of the lookup crate and every caller applies it: a launcher never loops through another launcher on `PATH`. The lookup exposes the sibling record's kind once.
- An `l/NAME` lookup refuses a sibling record of kind `direct` (exit 65) unless its directory is `<root>/<entrypoints_dir>` of a package in the same record, so another vendored set's launcher is refused and the set's own entry point is accepted. An `e/` lookup and every `ocx` caller refuse `toolchain` records only.
- An answer whose sibling record is the running launcher's own record is refused (78); a hard-linked copy of the same file with another record is not.
- The direct path counts `__OCX_LAUNCHER_DEPTH` like home launchers: it reads the inherited value, refuses at 32 or more with 78, and passes the value plus one to the child. A loop that mixes home and vendored launchers shares one counter.

## Record invariants

The record is the wire contract between `ocx` (writer) and the launcher (reader). Its shape and `validate` live in `ocx_launch::launch`.

- At most 1 MiB (`MAX_RECORD_BYTES`); `kind` first; `deny_unknown_fields` on every struct.
- `SCHEMA_VERSION` changes only with a read path that keeps already-published records resolving.
- `validate` refuses a record the writer must not produce (exit 65 in `ocx`) and one the launcher must not run (exit 78): invalid keys, a `self`, `content_dir` or `entrypoints_dir` that is not a relative path, an empty or NUL-bearing `command`, a duplicate `identifier` in `packages`, a duplicate `entrypoints_dir`, the target's `PATH` list separator in `content_dir` or `entrypoints_dir`, an `env` or `entrypoints` row naming an unlisted package, `env` rows not grouped in `packages` order, a value or argument the template scan rejects, a `${deps.NAME.installPath}` with no such dependency, any `${self.env.*}` (the writer expands it), and NUL in any string.
- The shared rows (`EnvVarAttribution`, `NameAttribution`) serve the report and the record. `package` and `EnvVarAttribution.value` are `Option` in the type to keep the report's shape, and `validate` refuses their absence in a record. `value` stays out of the published schema until the report publishes it.
- One kind type: `ocx_launch::ApplyKind` carries the published `ModifierKind` schema (name and doc text); `ocx_package` re-exports it as `ModifierKind`. Do not add a second type with that schema name; the reports golden would gain a second `$def`.
- Never edit a launcher directory that an older `ocx` published. Launcher files are built complete in a staging directory and published with one rename or link switch.

## Tests

- The lookup table, the template table and the record round-trip and refusal cases live in `ocx_launch`; they run on the host.
- Windows-only behaviour (`CreateProcessW`, batch refusal) is proven in CI (`acceptance-windows`), not on a Linux host. See [subsystem-ci.md](./subsystem-ci.md) for the shim workflow.
- A change to a launcher input re-cuts the blobs through the workflow; blobs, `RECORDED_SHA256` and `shim_inputs.sha256` are generated and never hand-edited.

## See Also

[adr_unified_launcher.md](../artifacts/adr_unified_launcher.md), [subsystem-package-manager.md](./subsystem-package-manager.md) (launcher writer and wire ABI), [subsystem-ci.md](./subsystem-ci.md), [arch-principles.md](./arch-principles.md).
