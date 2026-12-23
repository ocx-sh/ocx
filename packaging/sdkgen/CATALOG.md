---
title: OCX SDK Generator
description: Generate the Rust, Python or Java SDK for the ocx command line from its published JSON contract
keywords: [sdk, codegen, generator, rust, python, java, ocx]
---

# OCX SDK Generator

`ocx-sdkgen` writes the typed command layer of an OCX SDK: commands, flags,
report and error types, exit codes and environment variables. It reads the
machine interface `ocx` publishes, so an SDK follows the command line without
hand-written bindings.

It is a tool for people who maintain an SDK. To call `ocx` from your own
program, use a finished SDK instead: [Rust](https://github.com/ocx-sh/ocx-sdk-rust),
[Python](https://github.com/ocx-sh/ocx-sdk-python) or
[Java](https://github.com/ocx-sh/ocx-sdk-java).

## Usage

Replace `<version>` with a version listed for this package:

```sh
# Write the Python sources into src/generated
ocx package exec "ocx.sh/ocx/sdkgen:<version>" -- ocx-sdkgen --lang python --out src/generated
```

| Option | Meaning |
|---|---|
| `--lang` | `rust`, `python`, `java`, or `json` for the contract itself |
| `--out` | Directory to write to; created if absent |
| `--contract` | Read `reports.json`, `errors.json` and `cli.json` from this directory instead of the embedded copies |

The generator never deletes files. Remove sources it no longer writes by hand.

## Build your own generator

`--lang json` writes the contract instead of an SDK, for languages and tools
this generator does not cover:

```sh
ocx package exec "ocx.sh/ocx/sdkgen:<version>" -- ocx-sdkgen --lang json --out contract
```

| File | Holds |
|---|---|
| `cli.json` | Commands, flags, report type per command and `OCX_*` variables. Experimental: its layout may change in any 0.7.x release. |
| `reports.json` | JSON Schema of every `--format json` report |
| `errors.json` | JSON Schema of the error document, with exit codes and error slugs |

`cli.json` also lists hidden commands and variables that are not public. Check
`hidden`, `stability` and a variable's `visibility` before you build on an entry.

## What is in the package

- **The generator**, with the contract of the `ocx` build it was released with.
- **The conformance corpus**, cases that check an SDK against that contract. The
  package sets `SDKGEN_CORPUS` to its directory.

Pin the package by digest, and one pin covers the generator, the contract and
the corpus.

## Links

- Generator source: <https://github.com/ocx-sh/ocx/tree/main/crates/ocx_sdkgen>
- Signature trust policy: <https://github.com/ocx-sh/ocx/blob/main/packaging/sdkgen/trust-policy.toml>
- License: Apache-2.0
