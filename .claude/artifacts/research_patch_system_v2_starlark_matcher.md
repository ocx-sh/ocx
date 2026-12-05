# Research: Starlark `match(ctx)` predicate — budget, determinism, sandbox precedent

## Metadata

**Date:** 2026-12-04
**Domain:** security
**Triggered by:** patch system v2 — published rule set carrying `def match(ctx)` evaluated at every environment composition, including the launcher path
**Expires:** 2027-06-04

## Direct Answer

Yes: starlark-rust 0.14.2 (pinned in `Cargo.lock`) has a **deterministic tick budget**, a **heap cap** and a **call-stack cap**, all public on `Evaluator`. Use `set_max_tick_count` (not `before_stmt`). All three are best-effort and non-preemptive (checked every 1000 ticks), so they bound accidents and loops, not a hostile single huge builtin allocation. A wall-clock timeout cannot preempt either; the only true hard stop is process/OS level. Exhaustion maps to "no match + cannot-evaluate mark + reason", never a panic and never "match".

## 1. starlark-rust 0.14.2 limits (source: `~/.cargo/registry/src/*/starlark-0.14.2/src/`)

| Control | API | Source |
|---|---|---|
| Tick budget (deterministic) | `Evaluator::set_max_tick_count(u64) -> anyhow::Result<()>` (0 and double-set error); `check_tick_count_limit()`, `get_total_tick_count()` | `eval/runtime/evaluator.rs:1050-1097` |
| What a tick is | one function call or one loop back-edge; doc says deterministic and stable across harmless code or internals changes | `evaluator.rs:1043-1050`; increments at `eval/bc/instr_impl.rs:1291,1563,1584,1612,1634` |
| Check granularity | counter flushed and limits checked every `INFREQUENT_INSTRUCTION_CHECK_PERIOD = 1000` ticks, so overshoot up to ~1000 ticks | `evaluator.rs:131,1100-1121` |
| Abort | automatic: `run_infrequent_instr_checks` returns `Err(EvaluatorError::TickLimitExceeded(limit))` from `eval_module`/call | `evaluator.rs:1114-1125` |
| Heap cap | `set_max_heap_size(usize)`; counts `heap().peak_allocated_bytes() + frozen_heap().allocated_bytes()`; checked on the same 1000-tick cadence, **not on allocation** | `evaluator.rs:~970-1000`, `1117` |
| Heap caveat (from the doc comment) | Rust-heap storage of dict/struct not counted; doc says "should absolutely not be treated as a way to guarantee bounded memory use" | `evaluator.rs` doc of `set_max_heap_size` |
| Call depth | `set_max_callstack_size(usize)`, default `DEFAULT_STACK_SIZE = 50`; overflow error "Starlark call stack overflow" (`ErrorKind::StackOverflow`) | `evaluator.rs:134,960-970`; test `tests/call.rs:63-65` |
| Cooperative cancel | `set_check_cancelled(Box<dyn Fn()->bool>)`, polled in the same 1000-tick check, returns `EvaluatorError::Cancelled` | `evaluator.rs:520-527,1115` |
| Per-statement hook | `before_stmt_fn` is `pub(crate)`; the public route `before_stmt_for_dap(BeforeStmtFunc)` / `BeforeStmtFuncDyn::call -> crate::Result<()>` is `#[doc(hidden)]`, "not public API" (DAP). It can abort by returning `Err`, but it is unstable surface and instruments every statement (slower) | `eval/runtime/before_stmt.rs:30-90`, `evaluator.rs:495-511` |

Answers: (a) a deterministic budget exists, so wall-clock is not the only option; (b) abort is built in (error out of `eval_module`/call); (c) do not use the hidden DAP hook.

Gaps that matter: straight-line builtins make no ticks (`"x"*10**9`, `[0]*10**9`, big `range` to list, `sorted` of a large list): one such expression can allocate before the next check. Nothing preempts a pure builtin. `ocx_script` already notes this in `lib.rs:26` ("Nothing preempts a pure-compute Starlark loop") and sets only `set_max_callstack_size` today (`crates/ocx_script/src/engine.rs:66`); no tick or heap cap is set there.

## 2. Determinism hazards

- Spec: "The language is deterministic and hermetic" ([spec.md](https://github.com/bazelbuild/starlark/blob/master/spec.md)); dict and set iterate in insertion order; hash value is "unspecified" but not observable except via `hash()`. starlark-rust `hash(str)` (`stdlib/funcs/other.rs:238`) is a fixed function, not randomized, but its value is an implementation detail: ban or ignore it.
- Recursion: the spec makes same-declaration recursion a dynamic error. **starlark-rust does not forbid it; it bounds depth** (call-stack cap, `tests/call.rs:63`). Set the cap low.
- Floats: formatting is implemented in-crate (`values/types/float/float.rs:394-473` tests); NaN/inf/-0.0 exist. Not a hazard for a predicate if `ctx` carries no floats; keep floats out of `ctx`.
- `print`/`pprint`/`debug`/`breakpoint`/`call_stack`/`Internal` extensions: side-effect or unstable output (`stdlib.rs:55-102`, "Debug ... output should not be considered stable"). Exclude. No time/random builtins exist in the standard globals (grep of `stdlib/` finds none); only OCX-added globals could introduce them.
- Dialect flags (`starlark_syntax-0.14.2/src/dialect.rs:36-70,86-100`): start from `Dialect::Standard` (types off, f-strings off, top-level stmt off, keyword-only off) and set `enable_load: false` (as `engine.rs:40-45` already does), `enable_lambda` may stay or go (disable to shrink surface). Do not use `Extended`/`AllOptionsInternal`.
- Globals: build from `GlobalsBuilder::standard()` plus at most `Map`/`Filter`/`SetType`/`StructType`; do not copy `SCRIPT_EXTENSIONS` from `engine.rs:15-29` (it carries Print/Debug/Json). `fail()` stays (standard) and must map to "cannot evaluate".
- Values escape: freezing happens after module eval; evaluate `def match` in a fresh module per run (or freeze once and call the frozen function) so no state leaks between runs. Host thread-locals in `ocx_script/host.rs` must not be reused.

## 3. Sandbox / budget precedent

- **Kubernetes CEL** ([docs](https://kubernetes.io/docs/reference/using-api/cel/)): cost units "independent of system load and hardware" and "deterministic"; comparisons cost 1, list literal 40, regex ops `len(re)*len(input)`. Two layers: **static estimated worst-case cost** at write time (API rejects the expression) and **runtime budget** (execution halted, error). On exhaustion: error, then `failurePolicy` decides ([ValidatingAdmissionPolicy](https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/)): evaluation failures (errors, cost overruns) are enforced only with `Fail` (default), skipped with `Ignore`; a clean `false` is always enforced. Numeric budgets were not on the fetched pages (not verified here).
- **Bazel/Buck2 Starlark**: the language guarantees finiteness (no recursion by spec, no while); Buck2 uses starlark-rust, which adds the tick/heap/stack caps above. Bazel evaluates loaded files once per build and caches the frozen result; ordering is insertion order. Neither exposes a "cost" notion to users; exhaustion is a hard build error.
- **OPA Rego**: non-deterministic builtins (`http.send`, time, rand) are cached per-query so one evaluation sees one value; `strict-builtin-errors` turns builtin errors from "undefined" into halt ([http.send docs](https://www.openpolicyagent.org/docs/policy-reference/builtins/http)). Default Rego behaviour: error becomes undefined, i.e. rule does not fire (fail-open for allow rules, fail-closed for deny): the polarity must be chosen deliberately.
- Tilt, Copybara, Pants: use Starlark/Python for config with no sandbox budget; not applicable to hostile scripts (not researched further).

Pattern to copy: static cap at publish/validate time plus runtime budget, and an explicit, separately-named failure policy for "could not evaluate".

## 4. Caching evaluated results

Key `(script digest, input digest, evaluator generation)` is sound because the language is deterministic and the budget makes the outcome of a run reproducible (same ticks, same result, same failure). Precedent: Bazel caches by action input digest plus tool version; OPA caches builtin results per query; the evaluator generation must bump on any starlark-rust upgrade or `ctx` field change, since tick counts are "stable" only per version (doc comment, `evaluator.rs:1045`). Cache "cannot evaluate" results too (same key) or a bad script re-burns its budget on every compose. No published precedent was found for the exact 3-tuple; it follows build-cache practice.

## 5. Context-object versioning

- **CEL**: environment gated by version; API server rejects writes using features newer than itself but keeps evaluating already-stored ones ([CEL page](https://kubernetes.io/docs/reference/using-api/cel/), compatibility paragraph). Direct model for a declared API level.
- **GitHub Actions**: missing context property evaluates to empty string, no error, no version declaration ([contexts](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts)). Anti-pattern for a predicate: silent empty makes `match` wrongly true or false.
- **Bazel `ctx`**: gated by `--incompatible_*` flags and `bazel_features`, not by the script (not verified here beyond ctx being the rule-context object).

## 6. Recommendation for OCX

- **Mechanism**: `set_max_tick_count` + `set_max_heap_size` + `set_max_callstack_size`, all before `eval_module`, fresh `Module` per run; also `set_check_cancelled` against a wall-clock deadline as a non-deterministic backstop only (it cannot preempt a builtin).
- **Defaults** (judgement, not measured; calibrate with `get_total_tick_count` on real rule sets): ticks 100_000 (effective overshoot <=1000), callstack 16 (ceiling 50), heap 8 MiB, script size cap 16 KiB (reject at publish and at load), `ctx` data size bounded at construction. A launcher-path run reasonably uses the same numbers; cheap predicates use <1000 ticks.
- **Exhaustion**: any of `TickLimitExceeded`, `HeapLimitExceeded`, `StackOverflow`, `Cancelled`, `fail()`, parse error, non-bool return, undeclared `ctx` field: result "no match" with a reason and a persisted "cannot-evaluate" mark (reported, cacheable). Never match on error; never panic. Make the polarity of the "no" explicit in the report so a deny-style rule can be handled by the caller (K8s `failurePolicy` analogue; consider a per-rule-set `on_error` later, default no).
- **Builtins/dialect**: `Dialect::Standard` with `enable_load=false`; `GlobalsBuilder::standard()` plus `Map`/`Filter`/`SetType`/`StructType` at most; no Print/Debug/Json/Breakpoint/Internal/CallStack, no `ocx.run`, no filesystem or env access, no `ocx_script` host module. `ctx` is a frozen read-only struct (strings, bools, ints, lists; no floats).
- **Versioning**: rule set declares `api_level = N`; the loader rejects a rule set whose level exceeds the evaluator's (CEL-style) instead of evaluating with missing fields; `ctx` only grows; accessing an unknown attribute is an error, not an empty string (avoid the GitHub Actions behaviour). Evaluator generation in the cache key includes starlark version and level.
- **Shipping**: inline in the TOML document as `script_source` (single file, no `load`); digest the exact bytes; reject non-UTF-8 and over the cap; parse once at validate/publish time as a static check (parse, `match` defined with one parameter), mirroring the K8s static-plus-runtime split.
- **Residual risk**: single builtin allocations (`"x"*10**9`) before the next tick check and any starlark-rust panic are not bounded in-process; run the launcher-path evaluation behind the process boundary that already exists, or accept the risk and treat scripts as published by trusted signers only (trust policy). Evaluate before hardening decisions with a hostile-script test set (huge repetition, deep recursion, nested comprehensions).
