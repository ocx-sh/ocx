# ocx_sdkgen

The published-document contract: the JSON Schema subset `reports`, `errors` and `cli.json` may use, and the lint that
holds them to it, and the generator that turns the contract into an SDK in Rust or Python.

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

`ocx-sdkgen --lang rust|python --out <dir>` writes an SDK, one module per file listed below, from the contract documents.

| `--lang` | Files |
|---|---|
| `rust` | `commands.rs` `contract.rs` `env.rs` `exit.rs` `lib.rs` `runtime.rs` `spawn.rs` `types.rs` `wire.rs` |
| `python` | `__init__.py` `commands.py` `contract.py` `env.py` `exit.py` `runtime.py` `spawn.py` `types.py` `wire.py` |

The goldens under `tests/golden/` are the committed output; a contract change fails the identity tests until they are
regenerated:

```sh
cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust
cargo run -p ocx_sdkgen -- --lang python --out crates/ocx_sdkgen/tests/golden/python
```

Tests:

| Target | Runs |
|---|---|
| `//crates/ocx_sdkgen:sdk_rust` | The Rust golden compiled in and run against a fake child and the Bazel-built `ocx`. |
| `//crates/ocx_sdkgen:sdk_python` | The Python golden under `tests/python/` (`run.py`), one Rust test per Python module. Needs Python 3.12 or newer: `SDKGEN_TEST_PYTHON`, then `python3`, `python`, `py -3`; none fitting fails. |
| CI job `sdk-floor-python` | `ruff` over the Python golden and its harness, `pyright` (Linux, Windows, Darwin; strict on the golden only), then `run.py --exclude real_binary`. |

On Windows the fake-child tests of the Python suite skip with a stated reason; the decode, spawn-table and golden
checks run.
