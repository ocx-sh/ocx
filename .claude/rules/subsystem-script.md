---
paths:
  - crates/ocx_script/src/**
---

# Script Subsystem — Starlark Host Style Guide

Style rule for host-side `#[starlark_module]` surface at `crates/ocx_script/src/`. Derived from the [Bazel `.bzl` style guide](https://bazel.build/rules/bzl-style). Applies to every host-allocated typed value there.

Starlark surface is a persistent contract: a script written today must run on future OCX versions. Settle conventions once; do not re-litigate per addition.

## Naming Conventions

| Element | Casing | Example | Mirrors |
|---|---|---|---|
| Type namespaces (root-level on `ocx`) | lowercase, matches attribute name on values holding an instance | `ocx.os`, `ocx.arch` | Bazel `@platforms//os:linux`, Buck2 `host_info().os` |
| Enum variants in a type namespace | PascalCase, mirrors Rust enum variant exactly | `ocx.os.Linux`, `ocx.arch.Amd64` | Rust `OperatingSystem::Linux` / `Architecture::Amd64` |
| Type tag (`type(value)`), primitive/enum-like values | lowercase common noun, matches namespace name | `type(ocx.os.Linux) == "os"`, `type(ocx.arch.Amd64) == "arch"` | starlark-rust `"int"`, `"bool"`, `"string"`, `"namespace"`, `"set"`, `"dict"`, `"function"` |
| Type tag, record-like values (multi-attribute) | PascalCase | `type(p) == "Platform"`, `type(r) == "RunResult"` | starlark-rust `"AnyArray"`; Bazel `"Provider"`, `"Label"`, `"Field"` |
| Host functions on `ocx` (args / side effects) | snake_case method (parens always) | `ocx.run(...)`, `ocx.read_file(path)` | Buck2 `host_info()` |
| Host attributes on `ocx` (per-run constant, no args) | snake_case attribute (no parens) | `ocx.target_platform` | Buck2 `ctx.attr.<name>` |
| Instance attributes on typed values | snake_case, canonical domain short form | `p.os`, `p.arch`, `p.is_any`, `r.exit_code` | Bazel `ctx.attr`, Buck2 `host_info().os` |

- **Lowercase namespace.** `p.os == ocx.os.Linux` reads as one thought when attribute and namespace share a word. Variant keeps Rust enum case: new `OperatingSystem::FreeBSD` becomes `ocx.os.FreeBSD`, no renaming step.
- **Type-tag split.** Follows starlark-rust built-ins: primitive/enum-like values report lowercase tags, record-like values PascalCase. `os`, `arch` take the primitive path; `Platform`, `RunResult` the record path.
- **Attribute vs method on `ocx.*`.** Default is method (signals host-side call). Attribute only for a **per-run constant** with no args and no side effects. `ocx.target_platform` (platform from the `-p` flag) is the canonical case. Materialize such attributes at globals-build time inside the `ocx_module` namespace closure (`b.set("name", value)`), with `host::scoped` installed beforehand. Bare noun `ocx.platform` stays rejected (unclear intent); `target_platform`, `package_root`, `content_root`, `scratch_root` are legal attributes.

## Typed Value Authoring

Each host-exposed typed value lives in its own file under `crates/ocx_script/src/`:

- File name `{type}_value.rs` (`os_value.rs`, `arch_value.rs`, `platform_value.rs`), except `run_result.rs`.
- Wrapper type name = Starlark-side short form (`OsValue`, `ArchValue`, `PlatformValue`, `RunResultValue`): boundary stays single-named.
- Internal Rust enums (`OperatingSystem`, `Architecture`) stay fully spelled: boundary projects, does not rename.
- Wrapper implements `StarlarkValue<'static>` via `#[starlark_value]` and `ProvidesStaticType + Allocative + Debug + Display + Clone + Copy`-where-cheap.
- `Display` returns the canonical OCI / domain string (`"linux"`, `"darwin"`, `"amd64"`), so `str(value)` is meaningful.
- `equals(&self, other) -> crate::Result<bool>` compares the inner discriminant. Cross-type comparisons (`ocx.os.Linux == ocx.arch.Amd64`, `ocx.os.Linux == "linux"`) return `false`; never panic, never raise.
- Variant-namespace registration walks the Rust `VARIANTS` const:

  ```rust
  for variant in OperatingSystem::VARIANTS {
      builder.set(variant.starlark_name(), OsValue(*variant));
  }
  ```

  No hand-written variant list: Rust/Starlark drift is locked out by construction.

### Optional / variant surfaces

Value with two shapes (sentinel and populated, e.g. `Platform::Any` vs `Platform::Specific`): expose **a `T | None` attribute plus a companion `is_*` boolean on the same value** — never a tagged-union type.

```python
p = ocx.target_platform
if p.is_any:
    ...
else:
    expect.eq(p.os, ocx.os.Linux)
```

`p.os` is `OsValue | None`, `p.arch` is `ArchValue | None`, `p.is_any` is `bool`. No separate `PlatformAny` / `PlatformSpecific` type: doubles the surface, adds nothing the boolean lacks. Mirrors Buck2 `host_info` and starlark-rust `T | None`.

### Closed enum sets only

Every variant exposed in a Starlark namespace must be in the Rust `VARIANTS` const. No `Other(String)` escape hatch: an unsupported variant fails at the Rust boundary (parse / `TryFrom` time), not in a script.

## Host Function Authoring

- Every `#[starlark_module]` function carries a `///` rustdoc; `Globals::documentation()` surfaces it into the host-API reference.
- Summary line = surfaced one-liner: precise return-type signature plus one-sentence purpose, no prose paragraph:

  ```rust
  /// `ocx.env(name) -> str | None` — reads a variable from the child-visible environment.
  ```

- Reuse `sl_error::{fail, script_type}` for error paths. No ad-hoc error sites that bypass the firewall.

## Matcher Kind (`patch.v2` rule sets)

`ocx_script` also hosts the matcher vocabulary (version spec, matcher kinds, subject, verdict) and the Starlark matcher, so `ocx_package_manager` evaluates rule sets without `ocx_cli` in the call chain. Crate edges: `ocx_script → ocx_package` (for `Version`), consumed by `ocx_package_manager`. `adr_patch_config_v2.md` §§ 7.5-7.6, 10.

- Entry point is `match(ctx)` over inline `script_source`; pure globals only, no process or filesystem host functions.
- Each call runs under a deterministic tick budget plus heap and call-stack caps (in code, never configuration); an exceeded cap is a cannot-evaluate no, which only `mode = "strict"` turns into an error.
- Builtins call the same Rust functions as the declarative kinds (parity by construction); never reimplement a comparison in script glue.
- The version comparison is the matcher's own order, never raw `Version::Ord`.
- Commands that recover a host never compose patches, so never evaluate a script matcher.

## Firewall Discipline

Enforced by `lib.rs::firewall_tests::no_starlark_import_outside_firewall`; the matcher kind does not change it.

- No `use starlark*`, `starlark::`, `starlark_syntax`, `starlark_map`, or `starlark_derive` import path outside `crates/ocx_script/src/**`.
- A typed Starlark value type is firewall surface even when it wraps a public type from another `ocx_*` crate; the wrapper never escapes.

## Test Surface (locks the contract)

Every new typed value gets, in the same change:

1. **Rust unit tests** in the new module:
   - `equals` is `true` for same variant, `false` for different.
   - Cross-type `equals` is `false` (e.g. `OsValue == ArchValue`).
   - `Display` roundtrips with the Rust enum's `Display`.
   - With attributes: `get_attr` returns the expected `Value` for every documented attribute and `None` (or `NoneType`) for the sentinel form.
2. **VARIANTS-parity structural test** (`variant_parity.rs`, one global test, extended per type): evaluate a `.star` snippet asserting every `Rust::VARIANTS` entry is a constant in the matching `ocx.*` namespace and `str(constant) == Rust::Display`. Breaks the build when a variant lands Rust-side but not Starlark-side.
3. **Acceptance test** in `test/tests/test_package_test_script.py`: attribute access from a `.star` snippet against a real materialized package, including a cross-type wall check (`ocx.os.Linux != "linux"`).

## Documentation

Host-API reference: `website/src/content/docs/reference/script-host-api.md`. Add, update or rename a host function or typed value: update the reference page in the **same commit**. Drift is a Block-tier finding in code review.

## Bazel Style Clauses Adopted Verbatim

From the Bazel `.bzl` style guide, unchanged:

- **Line length**: matches `rustfmt.toml` `max_width` (120).
- **Naming hygiene**: no `myFunction`, no abbreviated identifiers (`ann` → `annotation`, `t` → `text`); domain initialisms (`OCI`, `OS`, `URL`) keep canonical casing.
- **Function docs required** on every exported function; `doc=` strings (where applicable) are full sentences.
- **No magic strings** at script-facing boundaries: every domain value goes through a typed namespace.

## Cross-References

- [`workflow-feature.md`](./workflow-feature.md) — new typed value follows the contract-first TDD sequence.
- [`subsystem-tests.md`](./subsystem-tests.md) — script-surface acceptance tests live in `test/tests/test_package_test_script.py`.
- Bazel `.bzl style guide`: <https://bazel.build/rules/bzl-style> (external).
- Buck2 `host_info` reference: <https://buck2.build/docs/api/build/native/#host_info> (external).
