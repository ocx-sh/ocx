# ocx_sdkgen

The published-document contract: the JSON Schema subset `reports`, `errors` and `cli.json` may use, and the lint that
holds them to it, and the generator that turns the contract into an SDK in Rust, Python or Java.

**Tier:** internal

**May depend on:** none

**Named dependency exceptions:** none

## What it holds

| Item | Contract |
|---|---|
| `subset` | The keyword allowlist, the `x-ocx-*` markers, the vocabulary `$def` names and the shape predicates (unknown arm, tagged arm, opaque leaf) every reader of the documents shares. |
| `lint::run` | Rules `L01`–`L25` except `L20` over a schema document and `C01`–`C09` over the command grammar, plus the counts of what it read. |
| `lint::cross` | `C09`'s cross-document half: every root a command names is published in `reports`. |
| `lint::reconcile` | Subtracts `crates/ocx_schema/contract/exemptions.toml` (permanent, each citing a decision record) and `contract/waivers/<area>.toml` (a ratchet that only shrinks) from the findings; an unmatched finding, a stale entry or an exemption without `adr` reds. |

It reads the documents as JSON and links no `ocx_*` crate, so a waiver or golden edit never rebuilds the generator.

## Generator

`ocx-sdkgen --lang rust|python|java|json --out <dir>` writes an SDK, or with `json` the contract itself, from the contract documents. The Rust and Python SDKs are one
module per file listed below; the Java SDK is a tree of classes, described under Java layout.

| `--lang` | Files |
|---|---|
| `rust` | `commands.rs` `contract.rs` `env.rs` `exit.rs` `lib.rs` `runtime.rs` `spawn.rs` `types.rs` `wire.rs` |
| `python` | `__init__.py` `commands.py` `contract.py` `env.py` `exit.py` `runtime.py` `spawn.py` `types.py` `wire.py` |
| `java` | 431 files under `sh/ocx/sdk/`, `sh/ocx/sdk/json/` and `sh/ocx/sdk/types/` |
| `json` | `reports.json` `errors.json` `cli.json`, byte for byte the documents in `crates/ocx_schema/tests/golden/` |

The `json` output is what `--contract` reads. The layout of `cli.json` is experimental: it may change in any 0.7.x
release, and `schema_version` in the file moves when it does.

When the documents load, the generator refuses one choice id with two different value sets, two values of one set that
would get the same variant name, and a flag `x` with a bare form beside a sibling `x_bare`. A `cli.json` change that adds
one fails there, before any file is written.

The goldens under `tests/golden/` are the committed output; a contract change fails the identity tests until they are
regenerated. The generator never deletes, and the golden test fails on an extra or a missing file in any subdirectory, so
delete a golden file the generator no longer emits by hand:

```sh
cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust
cargo run -p ocx_sdkgen -- --lang python --out crates/ocx_sdkgen/tests/golden/python
cargo run -p ocx_sdkgen -- --lang java --out crates/ocx_sdkgen/tests/golden/java
```

Tests:

| Target | Runs |
|---|---|
| `//crates/ocx_sdkgen:sdk_rust` | The Rust golden compiled in and run against a fake child and the Bazel-built `ocx`. |
| `//crates/ocx_sdkgen:sdk_python` | The Python golden under `tests/python/` (`run.py`), one Rust test per Python module. Needs Python 3.12 or newer: `SDKGEN_TEST_PYTHON`, then `python3`, `python`, `py -3`; none fitting fails. |
| CI job `sdk-floor-python` | `ruff` over the Python golden and its harness, `pyright` (Linux, Windows, Darwin; strict on the golden only), then `run.py --exclude real_binary`. |

On Windows the fake-child tests of the Python suite skip with a stated reason; the decode, spawn-table and golden
checks run.

### Java layout

The Java output is an interface of this crate: the `ocx-sdk-java` repository compiles it. Its sources are `src/java.rs`,
`src/java/` and `templates/java/`. It holds 431 files in three packages. Each file starts with the generated-code header
and holds one top-level type, except the three `package-info.java` files, which hold none.

| Package | Files | Holds |
|---|---|---|
| `sh.ocx.sdk` | 134 | The client `Ocx`, the `<Words>Args` classes, `GlobalOptions`, one `<Id>Choice` enum per choice type, `Contract`, `Roots`, `PublicEnv`, the spawn and process classes, the exceptions. |
| `sh.ocx.sdk.json` | 12 | A zero-dependency JSON reader and writer, copied from templates. |
| `sh.ocx.sdk.types` | 285 | One class per contract type (structs, enums, tagged unions) and the decode helpers `Model`, `Wire`, `Unknowns`. |

Fixed text lives in `templates/java/` (53 files, embedded with `include_str!`); the emitters (`types.rs`, `args.rs`,
`tables.rs`, `client.rs`, `choices.rs`) write the rest from the IR. The one splice is the marker line `    // sdkgen:commands` in
`templates/java/sh/ocx/sdk/Ocx.java`: `client.rs` returns the command methods and the driver inserts them there. The
only third-party import in the output is `org.jspecify.annotations.Nullable`. The golden compiles clean under
`javac --release 17 -Xlint:all -Werror` with doclint.

### A new value in a choice set

When the CLI adds a value to a choice flag, each SDK shows it differently. The Rust enums are `#[non_exhaustive]`,
so a caller's `match` already has a wildcard arm. The Java enums are closed, so a new constant can break an
exhaustive `switch`. The Python aliases are `Literal` types, so only a type checker sees the change.
