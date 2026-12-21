# Plan: sdkgen argument shapes (one optional boolean per flag pair, typed choice values, a bare form)

## Status

- State:   done
- Feature-branch: hex/plan-sdkgen-argument-shapes
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-21
- Next:    /hex-finalize
- Reviewed: 02efe5713f03306fead94fb9205bda3271b934b0
- **Plan:** plan_sdkgen_argument_shapes
- **Active phase:** 1 - contract wave, three emitter pipelines, integration, three consumer orders
- **Step:** /hex-execute → review approved, next /hex-finalize
- **Last update:** 2026-12-21 (executed; review call 2 approved at 02efe5713; integration gate green)

---

## Overview

**Status:** Draft
**Author:** hex-plan
**Date:** 2026-12-21
**Issue/Ticket:** none in `ocx-sh/ocx`; step ISS.1 creates one issue in each SDK repository
**Related discussion:** [`sdkgen-paired-flag-tristate.md`](../../.agents/discussions/sdkgen-paired-flag-tristate.md) (handed off, 13 settled items)
**Related ADR:** [`adr_ocx_interface_contract.md`](./adr_ocx_interface_contract.md) (the documents the generator reads)

## Objective

`ocx-sdkgen` emits one boolean per command-line switch. A `--X` / `--no-X` pair therefore becomes two
booleans, an explicit `false` sends nothing, and the caller cannot tell "no" from "not specified". A
choice flag is a free string, and a flag with an optional value cannot be sent without one.

After this plan the generated argument classes of the Java, Python and Rust SDKs say what the command
line means:

1. A switch pair is one optional boolean: true sends `--X`, false sends `--no-X`, unset sends neither.
2. A choice flag takes a typed value from its closed set.
3. A flag with an optional value can be sent bare.
4. The three SDK repositories are regenerated and their call sites moved.

## Scope

### In Scope

- The generator: `crates/ocx_sdkgen/src/{ir.rs,shape.rs,java.rs,java/**,python.rs,rust.rs,lib.rs}`.
- Its tests and the three goldens under `crates/ocx_sdkgen/tests/`.
- The in-repository consumer crate `crates/ocx_sdk_consumer`, which compiles the Rust golden.
- One GitHub issue in each of `ocx-sh/ocx-sdk-java`, `ocx-sh/ocx-sdk-python`, `ocx-sh/ocx-sdk-rust`.
- Regeneration and call-site moves in those three repositories, on local branches.

### Out of Scope

- `cli.json` and every other contract document: no field is added, the ledger and the baseline stay untouched.
- The runtime templates (`Argv.java`, `wire.py`, `wire.rs`): the existing `switch` and `flag` calls carry all three changes.
- `self setup --profile=<path>` / `--no-profile`: the positive side takes a value, so it is not a pair.
- The six lone negative switches (`no-tty`, `no-cache`, `no-libc-lint`, `no-default-annotations`, `no-modify-path`, `no-profile`): each stays one boolean.
- Relation checks (`conflicts`, `requires`, `required_unless`) in generated types: the CLI stays the one validator (exit 64, `usage_error`).
- Fields whose `id` differs from the flag (`dir`, `name`, `predicate_type`, `self_view`, `trusted_root`): names unchanged.
- Values the CLI accepts as aliases but `cli.json` does not list (`sh`, `pwsh`, `nu`, `github-actions`): the SDK refuses them today and cannot express them afterwards.
- An alias, a deprecation window or migration prose: nothing is released, so the old shape is replaced.

### Assumptions carried from the discussion (tentative there)

- No ruling on the stability level of the generated API shape is needed for this change.
- The compat gate needs no entry, because no gated document moves.

## Research

**Research artifacts** (all under `.agents/research/`):
[`research_sdkgen-double-check.md`](../../.agents/research/research_sdkgen-double-check.md) overrides the
other five where they disagree:
[`paired-flag-prior-art`](../../.agents/research/research_sdkgen-paired-flag-prior-art.md),
[`paired-flag-codebase-recon`](../../.agents/research/research_sdkgen-paired-flag-codebase-recon.md),
[`cli-json-census`](../../.agents/research/research_sdkgen-cli-json-census.md),
[`call-site-reading`](../../.agents/research/research_sdkgen-call-site-reading.md),
[`argument-mapping-audit`](../../.agents/research/research_sdkgen-argument-mapping-audit.md).

Numbers computed over `crates/ocx_schema/tests/golden/cli.json` of `origin/main` on 2026-12-21, the
base of the goal branch. The planning branch was five commits behind and held 43 pairs over 13 names;
`main` has since gained the pair `vendor_patches`. A step that finds another count re-counts from the
golden and reports it; it does not pin the number written here.

- 45 switch pairs over 14 names, none of them global; both sides agree on every other attribute.
- One couple outside the pair rule: `self setup` `--profile` (path) and `--no-profile` (switch).
- 16 SDK-visible choice flag ids, each with exactly one value set (`format` is owned by the runtime).
- 7 flag sites with an optional value, all with `require_equals`: `shell` and `ci` on `env` and
  `package env`, `build_timestamp` and `ci_annotations` on `package push`, `shell` on `self activate`.

Root cause: `ArgNode` in `ir.rs` never reads `overrides`, `require_equals` or `num_args.min`.

## Technical Approach

### Architecture Changes

```
cli.json ──► ir.rs lowering ──► Arg { …, negative, bare }  +  choice types (one per flag id)
                                   │
              ┌────────────────────┼────────────────────┐
        java/args.rs           python.rs             rust.rs
     Boolean + enum file    bool | None + alias   Option<bool> + enum
              └────────────────────┼────────────────────┘
                     existing runtime calls, unchanged:
        switch("pull", v == true)   switch("no-pull", v == false)
        switch("ci", bare)          flag("ci", [value.text], …, choices)
```

The pair rule, the bare rule and the choice table live once, in the lowering. Each emitter reads the
lowered form and never looks at `overrides` itself.

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| The pair rule is the predicate of lint `ARGS-VAL-02`: two visible plain switches in one command, the negative named `no-<positive>`, each id in the other's `overrides`. | The lint already holds every published `cli.json` to it with no waiver, so the generator derives the pair from the document as it is. |
| The lowering drops the negative argument and records it on the positive (`Arg.negative`). | One place decides; an emitter cannot forget the negative or emit both. |
| A pair is sent through two calls of the existing `switch`, a bare flag through `switch`, a typed value through `flag` with its wire text. | No runtime template changes, so the hand-reviewed runtimes and their tests stay as they are. |
| The value-set check inside `flag` stays in all three runtimes. | Python types are not enforced at run time; for Java and Rust it costs nothing and guards the generator. |
| One value type per flag id, never merged by equal value sets, never shared with a report type. | Settled in the discussion: `link_mode` and `symlink_mode` may diverge, and a report enum is open (it has an unknown member) while an argument set is closed. |
| Rust value enums and Python aliases live in the existing `commands` file; Java gets one file per enum. | Python and Rust keep their nine files; only Java must add files, because a public enum needs its own. |
| Rust value enums are `#[non_exhaustive]`. | A value added to `cli.json` later must not break a caller that matches on the enum. |
| A bare form is generated only with `num_args` 0 to 1 and `require_equals`. | Without `require_equals` a bare flag would take the next token as its value. |
| Goldens are regenerated once, at integration. | Hub rule of this repository; the three goldens also move together with the lowering. |

Open naming and gate questions:

1. [NEEDS CLARIFICATION: what is the name of an argument value type?] Recommended: `<FlagId>Choice`
   (`LazyModeChoice`, `ColorChoice`, `CiChoice`) — the bare id clashes with the report types
   `SignatureFormat`, `Forge` and `Transport` in all three SDKs; a suffix has no clash among the 412
   Java, 389 Rust and 461 Python names that exist, and clap itself names its type `ColorChoice`.
   Checked alternatives with no clash: `<FlagId>Arg`, `<FlagId>Value`, `<FlagId>Setting`,
   `<FlagId>Flag`, `<FlagId>Option` (the last reads badly in Rust).
2. [NEEDS CLARIFICATION: what is the Rust name of the setter that sends a flag bare?] Recommended:
   `with_<id>_bare()` (`with_ci_bare()`) — Rust has no overloads, `cli.json` does not say what a bare
   flag means so the name must be generic, and no argument id ends in `_bare`. Checked alternatives
   with no clash: `with_bare_<id>()`, `with_<id>_flag()`, `with_<id>_only()`, `with_<id>_unvalued()`.
3. [NEEDS CLARIFICATION: should the compat gate report a `--no-X` added beside an existing lone `--X`?]
   Recommended: not in this plan — the addition is compatible for the CLI, and for an SDK caller only
   an explicit `false` changes meaning (from nothing to `--no-X`); it is recorded under Risks.

## Component Contracts

Names below use the recommendations of the three open questions.

- **C-001** Pair lowering (`ir.rs`) — `Arg.negative: Option<Negative { long, help }>`. Within the
  visible arguments of one command node, a plain switch `N` with long `no-<P.long>` and a plain
  switch `P`, each id in the other's `overrides`, lower to the single argument `P` with
  `negative = Some(N.long, N.help)`; `N` is not an argument any more. Edge cases, each leaving both
  arguments as they are today: `overrides` missing or one-sided; either side hidden or deprecated;
  either side not a switch (the `self setup --profile` shape); either side a `stdin_secret`. A lone
  `--no-X` keeps `negative = None`. At the anchor: 45 arguments carry a negative.
- **C-002** Bare lowering (`ir.rs`) — `Arg.bare: bool`, true exactly for a flag that is not a switch
  and not `multiple`, with `num_args.min == 0`, `num_args.max == 1` and `require_equals`. The same
  arity without `require_equals` is not bare. At the anchor: 7 sites, the ones listed under Research.
- **C-003** Choice types (`ir.rs`, `shape.rs`) — one type per id of an SDK-visible choice argument
  (command arguments and globals outside `OWNED_GLOBALS`), sorted by name, members in document order
  and equal to the `ValueKind::Choice` payload (hidden values excluded, as today). Name:
  Pascal-cased id plus `Choice`. One id with two different value sets fails the lowering with an
  `IrError` that names the id and the second site. The list is a function over the lowered `Ir`, not
  a field of `Ir`, so no `Ir { .. }` literal moves. At the anchor: 16 types, `format` not among them.
- **C-004** Pair doc text (`shape.rs`) — one function all three emitters call. For a pair it yields,
  in this order: the positive help; a sentence that the true value passes `--X`; a sentence that the
  false value passes `--no-X`, followed by the negative help when it is not empty; the sentence that
  the unset value passes neither flag and ocx decides. The caller supplies the three literals of its
  language (`true` / `false` / never called, or `True` / `False` / `None`).
- **C-005** Java pair (`java/args.rs`) — a nullable `Boolean` field and one setter
  `with<X>(boolean value)` that returns a copy. Never called: neither flag. `true`: `--X`. `false`:
  `--no-X`. No class has a `withNo<X>` setter for a pair. A lone negative switch keeps
  `withNo<X>(boolean)`. The Javadoc is C-004.
- **C-006** Java choice enum (`java/choices.rs`, `java.rs`, `java/names.rs`) — one file
  `sh/ocx/sdk/<Name>.java` per choice type: a closed Java `enum`, one constant per value (value in
  upper case, `-` as `_`, so `default` is `DEFAULT`), and `value()` returning the wire text. The
  setter takes the enum (`withLazyMode(LazyModeChoice value)`); a repeatable choice flag takes a list
  of it. The new class names join the reserved-name and collision checks, so a clash fails
  generation. The Java SDK has 415 files today and one more per choice type (431 at the anchor).
- **C-007** Java bare setter (`java/args.rs`) — a bare flag has a second, no-argument setter
  (`withCi()`). After it the argv holds `--ci` alone; after `withCi(CiChoice.GITHUB)` it holds
  `--ci=github`; the last call wins. State: the value field plus one private boolean, and each
  setter resets the other. A flag that is not bare has no such setter (7 at the anchor).
- **C-008** Python pair (`python.rs`) — one keyword-only field `x: bool | None = None`. `True`:
  `--X`. `False`: `--no-X`. `None`: neither. The negative field does not exist, so
  `LockArgs(no_pull=True)` raises `TypeError`. A lone negative switch keeps `no_x: bool = False`.
  The field doc is C-004.
- **C-009** Python choice alias (`python.rs`) — `type <Name> = Literal[...]` in `commands.py`, one
  per choice type, exported from the golden `__init__.py` beside the argument classes. The field is
  typed with the alias (`lazy_mode: LazyModeChoice | None = None`; a repeatable flag
  `Sequence[<Name>]`). A value outside the set is still refused at run time with
  `not one of the accepted values`. The Python SDK keeps its nine files, and the output stays clean
  under `ruff check` and `ruff format --check` with `crates/ocx_sdkgen/tests/python/pyproject.toml`.
- **C-010** Python bare form (`python.rs`) — a bare flag accepts `True` besides its value
  (`ci: CiChoice | Literal[True] | None = None`). `True`: `--ci` alone. A value: `--ci=github`.
  `None`: nothing. The one field holds `True` or the value; `push` sends `switch(long, field is True)`
  and gives `flag` no value for `None` and `True`. `False` is never read as unset: it reaches `flag`
  as a value and raises `TypeError`, the runtime's answer today for any value that is no text.
- **C-011** Rust pair (`rust.rs`) — a private field `x: Option<bool>` and one setter
  `with_x(mut self, value: bool) -> Self`. Never called: neither flag. `true`: `--X`. `false`:
  `--no-X`. No struct has a `with_no_x` setter for a pair; a lone negative switch keeps its setter.
  The `struct_excessive_bools` allowance is still counted on the plain `bool` fields that remain.
  The doc comment is C-004.
- **C-012** Rust choice enum (`rust.rs`) — in `commands.rs`, exported at the crate root:
  `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] #[non_exhaustive] pub enum <Name>` with one
  variant per value (Pascal case, so `none` is `None` and `default` is `Default`) and
  `as_str(self) -> &'static str`. The setter takes the enum; a repeatable flag takes an iterator of
  it. A string argument does not compile (E0308). The Rust SDK keeps its nine files.
- **C-013** Rust bare setter (`rust.rs`) — a bare flag has a second setter `with_<id>_bare()`. After
  it the argv holds `--ci` alone; after `with_ci(CiChoice::Github)` it holds `--ci=github`; the last
  call wins. State: one private field `Option<Option<T>>` (unset, bare, a value). Generation fails
  when the bare setter's name equals another setter of the same struct.
- **C-014** In-repository consumer (`crates/ocx_sdk_consumer`) — compiles and passes against the
  regenerated Rust golden through the public API only: `with_verify(false)` where it called
  `with_no_verify(true)`; the struct-literal doctest writes `verify: None` and no `no_verify`, so it
  still fails with E0451 and nothing else; a new doctest proves a string passed to a choice setter
  fails with E0308.
- **C-015** Java SDK repository — generated tree equal to the generator's output; no hand-written
  call of a removed setter or of a string choice value; the suite of `task test:basic` passes;
  `docs/reference/setup-inputs.md` lists the setters the generated setup classes have; the committed
  `site/api-data` equals the doclet's output (`task api:check`).
- **C-016** Python SDK repository — generated tree and `generated-sha256` equal to the generator's
  output; the two bound doc examples and the two fences that cite them use `pull=False`; the typing
  negatives refuse
  a value outside a set and the removed field; `task types` and the unit tier pass.
- **C-017** Rust SDK repository — generated tree equal to the generator's output; the three call
  sites use the positive setter with `false`; every `compile_fail` doctest reports only its pinned
  code; `task test:unit` and the doctests pass.
- **C-018** Issues — one open issue in each SDK repository, created from the text under ISS.1; each
  order's pull request closes its issue.

## User-Experience Scenarios

The user is a developer who calls a generated SDK, or who maintains an SDK repository.

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | Sets a pair to true (`withPull(true)`, `pull=True`, `with_pull(true)`) | argv holds `--pull` | none |
| S-002 | Sets a pair to false | argv holds `--no-pull` | before this plan: argv held nothing, silently |
| S-003 | Leaves a pair unset | argv holds neither flag; ocx applies its own default | none |
| S-004 | Passes a typed choice value (`LazyModeChoice.NEVER`, `"never"`, `LazyModeChoice::Never`) | argv holds `--lazy-mode=never` | none |
| S-005 | Passes a value outside the set | Java and Rust: the call does not compile. Python: pyright reports the argument, and at run time the call is refused before the child starts | refusal text `not one of the accepted values` |
| S-006 | Asks for a bare optional-value flag (`withCi()`, `ci=True`, `with_ci_bare()`) | argv holds `--ci` with no value; with a value it holds `--ci=github` | Python `ci=False` raises `TypeError` and is never read as unset |
| S-007 | Reads the doc of a pair setter or field | it states what true, false and unset send | none |
| S-008 | Regenerates an SDK repository that still calls a negative setter | the build or type check fails at that call site and names the missing setter or field | Python at run time: `TypeError` for the unknown keyword |
| S-009 | Calls a lone negative switch (`withNoTty(true)`, `no_tty=True`) | unchanged: one boolean, `--no-tty` when true | none |
| S-010 | Calls `self setup` with `profile` and `no_profile` | unchanged: a path field and a boolean field | none |

## Interface changes

The surface is the API of the generated SDKs. Nothing is released, so each breaking change replaces
the old shape with no window. The changelog line of each change is its commit subject.

::::interface-change[A flag pair is one optional boolean]{#ic-pair-optional-boolean surface=generated-sdk kind=changed compat=breaking}
| Language | Before | After |
|---|---|---|
| Java | `withPull(boolean)`, `withNoPull(boolean)` | `withPull(boolean)`; never called means unset |
| Python | `pull: bool = False`, `no_pull: bool = False` | `pull: bool \| None = None` |
| Rust | `with_pull(bool)`, `with_no_pull(bool)` | `with_pull(bool)` over a private `Option<bool>` |
| argv for false | nothing | `--no-pull` |

:::example[The three states of a pair, in Python]{#ex-pair-python mode=pseudo side=after shape=code}
```python
LockArgs(pull=True)    # argv: --pull
LockArgs(pull=False)   # argv: --no-pull      before: nothing was sent
LockArgs()             # argv: neither flag
LockArgs(no_pull=True) # TypeError: unexpected keyword argument 'no_pull'
```
:::

:::example[A moved call site, in Java and Rust]{#ex-pair-call-sites mode=pseudo side=after shape=code}
```text
java   args.withNoConsent(true)        ->  args.withConsent(false)
rust   args.with_no_verify(true)       ->  args.with_verify(false)
```
:::
::::

:::evidence[A pair sends the flag, its negative or nothing]{#ev-pair-argv level=contract source=planned result=not-run covers=ic-pair-optional-boolean step=PY.1}
Test: test_a_pair_sends_the_flag_its_negative_or_nothing
Step PY.1 writes it in `crates/ocx_sdkgen/tests/python/test_sdk_argv.py`; step RS.1 writes `a_pair_sends_the_flag_its_negative_or_nothing` in `crates/ocx_sdkgen/tests/sdk_rust.rs`; step JV.1 writes `a_pair_is_one_nullable_boolean_with_one_setter` in `crates/ocx_sdkgen/src/java/args.rs`.
:::

::::interface-change[A choice flag takes a typed value]{#ic-choice-typed surface=generated-sdk kind=changed compat=breaking}
| Language | Before | After |
|---|---|---|
| Java | `withLazyMode(String)` | `withLazyMode(LazyModeChoice)`, a Java `enum` |
| Python | `lazy_mode: str \| None` | `lazy_mode: LazyModeChoice \| None`, a `Literal` alias |
| Rust | `with_lazy_mode(impl Into<String>)` | `with_lazy_mode(LazyModeChoice)`, an enum |

:::example[A typed value and a refused one]{#ex-choice-typed mode=pseudo side=after shape=code}
```text
java    new EnvArgs().withLazyMode(LazyModeChoice.NEVER)     // argv: --lazy-mode=never
java    new EnvArgs().withLazyMode("nevr")                   // does not compile
rust    EnvArgs::new().with_lazy_mode(LazyModeChoice::Never) // argv: --lazy-mode=never
rust    EnvArgs::new().with_lazy_mode("nevr")                // error[E0308]: mismatched types
python  EnvArgs(lazy_mode="never")                           # argv: --lazy-mode=never
python  EnvArgs(lazy_mode="nevr")                            # pyright error; refused at run time
```
:::
::::

:::evidence[A string does not reach a choice setter]{#ev-choice-typed level=contract source=planned result=not-run covers=ic-choice-typed step=RS.4}
Test: a_string_is_not_a_choice_value
Step RS.4 writes it as a `compile_fail,E0308` doctest in `crates/ocx_sdk_consumer/src/lib.rs`; step RS.2 writes `a_choice_setter_sends_the_wire_value` in `crates/ocx_sdkgen/tests/sdk_rust.rs`; step PY.2 writes `test_a_choice_outside_the_set_is_refused` in `crates/ocx_sdkgen/tests/python/test_sdk_argv.py`.
:::

::::interface-change[An optional-value flag can be sent bare]{#ic-bare-flag surface=generated-sdk kind=added compat=compatible}
| Language | Bare | With a value |
|---|---|---|
| Java | `withCi()` | `withCi(CiChoice.GITHUB)` |
| Python | `ci=True` | `ci="github"` |
| Rust | `with_ci_bare()` | `with_ci(CiChoice::Github)` |

:::example[Bare and valued, as argv]{#ex-bare-flag mode=pseudo side=only shape=code}
```text
EnvArgs(ci=True)       # argv: --ci            (ocx detects the forge)
EnvArgs(ci="github")   # argv: --ci=github
EnvArgs(ci=False)      # TypeError: a boolean is no value
```
:::
::::

:::evidence[True sends the flag alone]{#ev-bare-flag level=contract source=planned result=not-run covers=ic-bare-flag step=PY.3}
Test: test_true_sends_an_optional_value_flag_bare
Step PY.3 writes it in `crates/ocx_sdkgen/tests/python/test_sdk_argv.py`; step RS.3 writes `the_bare_setter_sends_the_flag_alone` in `crates/ocx_sdkgen/tests/sdk_rust.rs`; step JV.3 writes `an_optional_value_flag_has_a_no_argument_setter` in `crates/ocx_sdkgen/src/java/args.rs`.
:::

:::not-verified{#nv-1}
- No example above has run: each is a sketch, and each named test is planned, not written.
- No test in this repository compiles or runs the Java golden. Java behaviour is proven only in `ocx-sdk-java` (order SDJ).
- No gate in this repository type-checks the Python golden. The pyright proof that a value outside a set is refused is written in `ocx-sdk-python` (step SDP.2).
- Whether `task api:check` (Python), `task rust:semver` (Rust) and the Java API baseline pass, report or block on the removed setters is not established; each order reports the outcome.
- Whether the first canary image reproduces the locally generated trees byte for byte is established only by the pin steps, after the merge.
- Whether the Python and Rust SDK repositories commit other files derived from the generated tree, as the Java repository does with `site/api-data`, was not searched; each order's lint lane answers it.
- Explorers and the reviewer read the code and ran nothing, with one exception: the Python runtime was run with a boolean flag value and raised `TypeError`. Every line anchor is a reading at the planning anchor.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| JV | C-001, C-002, C-003, C-004 (consumed); C-005, C-006, C-007; S-001, S-002, S-003, S-004, S-005, S-006, S-007, S-008, S-009, S-010 | `crates/ocx_sdkgen/src/java.rs`, `crates/ocx_sdkgen/src/java/args.rs`, `crates/ocx_sdkgen/src/java/names.rs`, `crates/ocx_sdkgen/src/java/choices.rs`, `crates/ocx_sdkgen/src/lib.rs` | 1 | — | | merged |
| PY | C-001, C-002, C-003, C-004 (consumed); C-008, C-009, C-010; S-001, S-002, S-003, S-004, S-005, S-006, S-007, S-008, S-009, S-010 | `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/tests/python/test_sdk_argv.py` | 1 | — | | merged |
| RS | C-001, C-002, C-003, C-004 (consumed); C-011, C-012, C-013, C-014; S-001, S-002, S-003, S-004, S-005, S-006, S-007, S-008, S-009, S-010 | `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/tests/sdk_rust.rs`, `crates/ocx_sdk_consumer/tests/api.rs`, `crates/ocx_sdk_consumer/src/lib.rs` | 1 | — | | merged |

C-015 to C-018 are in no Scope cell: the consumer orders and step ISS.1 cover them, and those are
not rows of this table.

```mermaid
graph TD
    accTitle: Contract wave, three emitter pipelines, integration and three consumer orders
    accDescr: The contract wave lands the lowering first. JV, PY and RS then run in parallel as one wave and meet at the integration step INT, which regenerates the goldens. ISS creates the three issues at the start. The consumer orders SDJ, SDP and SDR start after INT. Their pin steps follow the merge of this change and the first canary image.
    CW[Contract wave: the lowering]
    ISS[ISS three issues]
    subgraph W1["Wave 1, parallel"]
        JV[JV Java emitter]
        PY[PY Python emitter]
        RS[RS Rust emitter and consumer crate]
    end
    INT[INT regenerate goldens, gate]
    subgraph ORD["Consumer work orders"]
        SDJ[SDJ ocx-sdk-java]
        SDP[SDP ocx-sdk-python]
        SDR[SDR ocx-sdk-rust]
    end
    PIN[Pin steps, after merge and canary]
    CW --> JV
    CW --> PY
    CW --> RS
    JV --> INT
    PY --> INT
    RS --> INT
    INT --> SDJ
    INT --> SDP
    INT --> SDR
    ISS -.-> SDJ
    ISS -.-> SDP
    ISS -.-> SDR
    SDJ --> PIN
    SDP --> PIN
    SDR --> PIN
```

**Critical path:** contract wave → RS (four steps) → INT → SDJ (three steps) → pin steps after the merge.

**Shippable after wave:** 1, once INT has run. Between the contract wave and INT the branch compiles,
but the three golden guards, `sdk_python`, `sdk_rust` and `ocx_sdk_consumer` are red or unmeasured,
because the committed goldens still hold the old shape.

## Implementation Steps

Rules for every step:

- Write the named test first and see it fail for the stated reason. Then write the change and see it
  pass. Show both outcomes.
- A pin test is green before and after the change, because it holds behaviour that must not move.
  Prove it can go red with the mutation the step names: apply it, run, show the diff, revert.
- Run only the step's own test command. Never run `task verify`, `task verify:scoped` or
  `cargo test --workspace` inside a step.
- A PY or RS step regenerates its language's golden in its worktree before its first test command
  (`cargo run -q -p ocx_sdkgen -- --lang <lang> --out crates/ocx_sdkgen/tests/golden/<lang>`),
  because the emitter's own test module compares against the golden too. It restores the directory
  before it commits (`git checkout -- <dir>` and `git clean -fd <dir>`). No step commits a golden.
- Run cargo with the worktree's own target directory. The first cargo step of a worktree runs
  `task git:submodules` before it.
- A line number is an anchor at planning time. Search for the named symbol when it moved.
- Every commit uses the subject its step gives and carries no `Co-Authored-By` trailer.
- A step that needs a file outside its pipeline's file set returns `infeasible`.

### Contract wave

One commit, before any worktree is cut. It lands the lowering that all three pipelines read, with
its tests, so the contract is real data and not a stub.

- [ ] **Stubs:** the lowered form and the shared helpers
  - Files: `crates/ocx_sdkgen/src/ir.rs`, `crates/ocx_sdkgen/src/shape.rs`,
    `crates/ocx_sdkgen/src/java/names.rs`, `crates/ocx_sdkgen/src/python.rs`,
    `crates/ocx_sdkgen/src/rust.rs`
  - Public API: `Arg.negative: Option<Negative>`, `Arg.bare: bool`, `Negative { long, help }`, the
    choice-type list (C-003), the pair doc function (C-004). `ArgNode` reads `overrides` and
    `require_equals`, `Arity` reads `min`.
  - Compile fix, not contract: every struct literal of `Arg` in the test modules of
    `crates/ocx_sdkgen/src/java/names.rs`, `crates/ocx_sdkgen/src/python.rs` and
    `crates/ocx_sdkgen/src/rust.rs` gains `negative: None, bare: false`. This is the one place the
    contract wave touches a file a pipeline owns; it lands before the pipelines start.
- [ ] **Contract tests:** in the test modules of `ir.rs` and `shape.rs`
  - Covers: C-001, C-002, C-003, C-004, S-009, S-010
  - `a_switch_pair_lowers_to_one_argument_with_its_negative`: an inline document with `pull` and
    `no-pull`; red because the lowering returns two arguments.
  - `a_couple_outside_the_pair_rule_stays_two_arguments`: one case per edge of C-001 and a lone
    `--no-tty`. A pin test: green before the change; mutation, drop the `overrides` condition from
    the rule and the one-sided case goes red.
  - `every_golden_pair_is_lowered_and_no_negative_side_is_left`: over `tests::documents()`, 45 pairs;
    it also asserts that at least 88 commands were read, so a reader that stops early cannot pass.
  - `an_optional_value_flag_is_marked_bare`: the 7 sites of the golden by command and id, and an
    inline flag without `require_equals` that is not bare.
  - `choice_types_are_one_per_flag_id`: 16 names in order, `format` absent, and an inline document
    where one id has two sets fails and names the id.
  - `the_pair_doc_names_both_flags_and_the_unset_case`.
  - Commit subject: `feat(sdkgen)!: read flag pairs, optional values and choice sets from cli.json once for all three SDK backends`

Check: `cargo test -p ocx_sdkgen --lib ir::tests::` and `cargo test -p ocx_sdkgen --lib shape::`
pass. This commit changes what the generator emits: until its pipeline lands, an emitter writes the
positive side of a pair as a plain boolean and no negative side at all. The golden guards in
`src/lib.rs`, `python.rs` and `rust.rs` are red from here to INT. Both are expected, and no step
treats them as a finding.

### Pipeline steps

#### JV: the Java emitter

Test command of every JV step: `cargo test -p ocx_sdkgen --lib java::`. No Java test module reads
the golden.

- [ ] **Step JV.1:** Emit a pair as one nullable boolean with one setter
  - Files: `crates/ocx_sdkgen/src/java/args.rs`
  - Covers: C-001, C-004, C-005, S-001, S-002, S-003, S-007, S-008, S-009, S-010
  - Details: `Slot::new` (`args.rs:58`) maps a switch with a negative to a nullable `Boolean`; the
    setter keeps the parameter type `boolean`; `push` (`:209`) sends the positive long when the field
    is true and the negative long when it is false, through `switchFlag`. Red first:
    `a_pair_is_one_nullable_boolean_with_one_setter` (the source of `LockArgs` has
    `withPull(boolean value)` and names both `"pull"` and `"no-pull"` in `push`),
    `no_generated_class_has_a_setter_for_a_negative_side` (no `withNo<X>` for any of the 45 pairs;
    it asserts that 45 pair fields were found), `the_pair_setter_javadoc_states_the_three_cases`.
    Pin test: `a_lone_negative_switch_keeps_its_boolean` (`withNoTty(boolean value)` and, on
    `SelfSetupArgs`, `withNoProfile(boolean value)` beside a path-typed `withProfile`); mutation,
    treat every `no-` switch as a negative side.
  - Commit subject: `feat(sdkgen)!: a Java SDK flag pair is one setter that sends the flag, its negative or nothing`
- [ ] **Step JV.2:** Emit one enum per choice type and take it in the setter
  - Files: `crates/ocx_sdkgen/src/java/choices.rs`, `crates/ocx_sdkgen/src/java.rs`, `crates/ocx_sdkgen/src/java/args.rs`, `crates/ocx_sdkgen/src/java/names.rs`, `crates/ocx_sdkgen/src/lib.rs`
  - Covers: C-003, C-006, S-004, S-005
  - Details: Red first: `a_choice_flag_takes_its_enum` (`withLazyMode(LazyModeChoice value)`; no
    choice setter takes `String`), `one_enum_file_per_choice_type` (16 files under `sh/ocx/sdk/`,
    `CompressionLevelChoice` holds `DEFAULT("default")`), `a_choice_type_name_that_collides_is_refused`
    (a report type named `LazyModeChoice` in an inline IR fails generation). Then move the count in
    `the_java_backend_writes_the_whole_sdk_to_disk` (`lib.rs:315`) from 415 to 415 plus the number of
    choice types; that test needs a second command,
    `cargo test -p ocx_sdkgen --lib the_java_backend_writes_the_whole_sdk_to_disk`. `push` passes
    `value()` to the unchanged `argv.flag`.
  - Commit subject: `feat(sdkgen)!: a Java SDK choice flag takes an enum of its accepted values`
- [ ] **Step JV.3:** Emit the no-argument setter of a bare flag
  - Files: `crates/ocx_sdkgen/src/java/args.rs`, `crates/ocx_sdkgen/src/java/names.rs`
  - Covers: C-002, C-007, S-006
  - Details: Red first: `an_optional_value_flag_has_a_no_argument_setter` (`EnvArgs` has `withCi()`
    and `withCi(CiChoice value)`; exactly 7 no-argument setters exist over all classes; `push` sends
    the bare flag through `switchFlag`), `the_last_setter_call_decides_bare_or_valued` (source-level:
    each setter resets the other state). The setter collision check accepts this one overload.
  - Commit subject: `feat(sdkgen): a Java SDK flag with an optional value can be sent without one`

#### PY: the Python emitter

Test command of every PY step, with the Python golden regenerated in the worktree first:
`cargo test -p ocx_sdkgen --lib python::`, then `cargo test -p ocx_sdkgen --test sdk_python`.

- [ ] **Step PY.1:** Emit a pair as one optional boolean field
  - Files: `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/tests/python/test_sdk_argv.py`
  - Covers: C-001, C-004, C-008, S-001, S-002, S-003, S-007, S-008, S-009, S-010
  - Details: `field_type` (`python.rs:1538`) and `bind` (`:1584`). Red first, in `python.rs`:
    `a_pair_is_one_optional_boolean_field` and `no_class_has_a_field_for_a_negative_side` (45 found).
    In `test_sdk_argv.py`: `test_a_pair_sends_the_flag_its_negative_or_nothing` and
    `test_the_negative_field_is_gone` (`TypeError`). Pin test:
    `test_a_lone_negative_switch_is_unchanged`; mutation, treat every `no-` switch as a negative side.
  - Commit subject: `feat(sdkgen)!: a Python SDK flag pair is one field that sends the flag, its negative or nothing`
- [ ] **Step PY.2:** Emit a `Literal` alias per choice type and type the field with it
  - Files: `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/tests/python/test_sdk_argv.py`
  - Covers: C-003, C-009, S-004, S-005
  - Details: `value_type` (`:1528`), the import set of `commands()` (`:1789`), the name list of the
    golden `__init__.py`, and the name checks `unique_args` (`:226`) and `check` (`:185`). Red first:
    `a_choice_field_is_typed_with_its_alias`, `the_aliases_are_exported` and, in `test_sdk_argv.py`,
    the pin test `test_a_choice_outside_the_set_is_refused` (mutation: remove the choices tuple from
    the `bind` call). The nine-file test at
    `python.rs:1877` stays green.
  - Commit subject: `feat(sdkgen)!: a Python SDK choice field is typed with its accepted values`
- [ ] **Step PY.3:** Accept `True` for a bare flag
  - Files: `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/tests/python/test_sdk_argv.py`
  - Covers: C-002, C-010, S-006
  - Details: `values_of` (`:1554`) gives `flag` no value for `None` and `True`; `bind` adds
    `argv.switch(long, field is True)`. Red first: `a_bare_flag_field_accepts_true` and, in
    `test_sdk_argv.py`, `test_true_sends_an_optional_value_flag_bare` (`ci=True` gives `--ci`,
    `ci="github"` gives `--ci=github`, `ci=False` raises `TypeError`, the default sends nothing).
  - Commit subject: `feat(sdkgen): a Python SDK flag with an optional value takes True to send it without one`

#### RS: the Rust emitter and the in-repository consumer

Test command of RS.1 to RS.3, with the Rust golden regenerated in the worktree first:
`cargo test -p ocx_sdkgen --lib rust::`, then `cargo test -p ocx_sdkgen --test sdk_rust`.

- [ ] **Step RS.1:** Emit a pair as one `Option<bool>` with one setter
  - Files: `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/tests/sdk_rust.rs`
  - Covers: C-001, C-004, C-011, S-001, S-002, S-003, S-007, S-009, S-010
  - Details: `bind` (`rust.rs:1540`), `options_struct` (`:1407`), `default_value` (`:1488`). Red
    first, in `rust.rs`: `a_pair_is_one_optional_boolean_with_one_setter` and
    `no_struct_has_a_setter_for_a_negative_side` (45 found). In `sdk_rust.rs`:
    `a_pair_sends_the_flag_its_negative_or_nothing`. Pin test: `a_lone_negative_switch_is_unchanged`;
    mutation, treat every `no-` switch as a negative side.
  - Commit subject: `feat(sdkgen)!: a Rust SDK flag pair is one setter that sends the flag, its negative or nothing`
- [ ] **Step RS.2:** Emit one enum per choice type and take it in the setter
  - Files: `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/tests/sdk_rust.rs`
  - Covers: C-003, C-012, S-004, S-005
  - Details: `convert` (`:1506`) and `commands()` (`:1196`). Red first: `a_choice_setter_takes_its_enum`
    (no choice setter takes `impl Into<String>`), `one_enum_per_choice_type` (16, each
    `#[non_exhaustive]` with `as_str`; `BuildTimestampChoice` has the variant `None`). In
    `sdk_rust.rs`: `a_choice_setter_sends_the_wire_value`.
  - Commit subject: `feat(sdkgen)!: a Rust SDK choice flag takes an enum of its accepted values`
- [ ] **Step RS.3:** Emit the bare setter
  - Files: `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/tests/sdk_rust.rs`
  - Covers: C-002, C-013, S-006
  - Details: Red first: `a_bare_flag_has_a_second_setter` (7 over all structs) and
    `a_bare_setter_name_that_collides_is_refused` (an inline IR with the ids `ci` and `ci_bare`). In
    `sdk_rust.rs`: `the_bare_setter_sends_the_flag_alone`.
  - Commit subject: `feat(sdkgen): a Rust SDK flag with an optional value can be sent without one`
- [ ] **Step RS.4:** Move the in-repository consumer to the new API
  - Files: `crates/ocx_sdk_consumer/tests/api.rs`, `crates/ocx_sdk_consumer/src/lib.rs`
  - Covers: C-014, S-005, S-008
  - Details: `tests/api.rs:16,18` call `with_no_verify(true)`; the doctest at `src/lib.rs:38` names
    the field `no_verify` in a struct literal. Red first, with the golden regenerated in the
    worktree: `cargo test -p ocx_sdk_consumer` fails to compile at both sites. Change them to
    `with_verify(false)`. In the literal drop `no_verify` and write `verify: None`: `verify: false`
    would add E0308 against the `Option<bool>` field, and the doctest must report E0451 alone. Add the `compile_fail,E0308` doctest `a_string_is_not_a_choice_value`. Test command:
    `cargo test -p ocx_sdk_consumer`.
  - Commit subject: `test(sdkgen): the consumer crate builds a pair through its one setter and proves a string is no choice value`

### Issues

- [ ] **Step ISS.1:** Create one issue in each SDK repository (orchestrator, at the start of execution)
  - Covers: C-018
  - Details: `gh issue create --repo ocx-sh/ocx-sdk-<java|python|rust> --title <title> --body-file <file>`.
    Title: `Regenerate for flag pairs as one optional boolean, typed choice values and bare flags`.
    Body, with the call-site list of that repository's order filled in:

    ```markdown
    `ocx-sdkgen` changes the argument classes it emits. This repository regenerates and moves its call sites.

    What changes in the generated code:
    - A `--X` / `--no-X` pair is one optional boolean. True sends `--X`, false sends `--no-X`, unset sends neither. The negative setter or field is gone.
    - A flag with a closed value set takes a typed value, one type per flag.
    - A flag whose value is optional can be sent without one.

    Work:
    - [ ] regenerate against the new generator
    - [ ] move the call sites: <list from the order>
    - [ ] tests and docs: <list from the order>
    - [ ] move the generator pin to the first canary image that carries the change

    The pin moves after the generator change is on `main` of ocx-sh/ocx.
    ```

    The body holds nothing but the text above: no local path, no adoption number. Record the three
    issue links in this plan's Notes and hand each number to its order.

### Consumer work orders

The orders are not rows of the Parallelization table. The orchestrator runs them after INT, beside
each other. Every order works in a new git worktree under that repository's `.agents/worktrees/`, on
the local branch `sdkgen-argument-shapes` cut from its `origin/main` after `git fetch origin`. Each
order reads that repository's `AGENTS.md` first and follows its commit and verification rules, which
differ from this repository's. Nothing is pushed. Generated directories are never edited by hand.
Before its last step an order runs that repository's lint lane (`ocx exec -- task ci:lint`), which
holds the drift check of every committed file derived from the generated tree, and reports it.

`SDKGEN_SOURCE` points at the integrated tree of this plan, so the regeneration and the drift check
both read the new generator before a published image exists.

#### Order SDJ: ocx-sdk-java (issue from ISS.1)

- [ ] **Step SDJ.1:** Regenerate and move the plugin's call sites
  - Files: `ocx-sdk/src/generated/java/**` and `site/api-data/**` (both regenerated), `ocx-gradle-plugin/src/main/java/sh/ocx/gradle/internal/ExecRunner.java`, `OcxServiceState.java`, `EnvironmentValueSource.java` (same directory)
  - Covers: C-015, S-008
  - Details: Build the generator (`cargo build --release -p ocx_sdkgen` in this repository) and run
    `SDKGEN_SOURCE=<that binary> ocx exec -- task sdkgen:generate`. The build then fails at 16 call
    sites: `withNoConsent(true)` at `ExecRunner.java:348` and `OcxServiceState.java:338` becomes
    `withConsent(false)`; the 14 string values (`withLogLevel("warn")` 4, `withColor("never")` 4,
    `withLazyMode("never")` 6) become enum constants. Then `ocx exec -- task api:generate`: the
    committed API data follows every setter, and `task api:check` fails on a difference. Test:
    `ocx exec -- task plugin:functional`, then `ocx exec -- task api:check`.
- [ ] **Step SDJ.2:** Rewrite the three tests that pass an invalid string, and cover the new shapes
  - Files: `ocx-sdk/src/test/java/sh/ocx/sdk/ArgvTest.java`, `ArgsTest.java`, `integration/ValueCoverageTest.java` (same tree)
  - Covers: C-015, S-001, S-002, S-003, S-004, S-006
  - Details: `ArgvTest.java:410` (`withLogLevel("loud")`) tests the runtime refusal through `Argv.flag`
    directly. `ValueCoverageTest.java:150` (a NUL byte through `withCi`) moves to a free-string flag;
    `:161` (`withShell("no-such-shell")`) is deleted, because the call no longer compiles. Add: a
    pair sends the flag, its negative or nothing; `withCi()` sends `--ci` alone; an enum sends its
    wire value. `ArgsTest` (every setter returns a copy) must handle a no-argument setter. Test:
    `ocx exec -- task test:basic`.
- [ ] **Step SDJ.3:** Bring the setup-inputs reference in line with the generated setters
  - Files: `docs/reference/setup-inputs.md`
  - Covers: C-015, S-007
  - Details: Lines 62 to 67 cite `withNoHook` and `withNoCompletion`, which are gone; `withNoProfile`
    and `withNoModifyPath` stay. `scripts/doc_facts.py` compares the table with the generated setup
    classes. Test: the `docs:sources` task of that repository.
- [ ] **Step SDJ.4 (after the merge and the canary image):** Move the pin
  - Files: `gradle.properties`, `ocx.lock`
  - Covers: C-015
  - Details: Set the generator record (`gradle.properties:16`) to the first canary `sdkgen` image
    that carries this change, update the lock, regenerate without `SDKGEN_SOURCE`. The generated
    tree must not change. `ocx exec -- task sdkgen:check` passes. The pull request closes the issue.

#### Order SDP: ocx-sdk-python (issue from ISS.1)

- [ ] **Step SDP.1:** Regenerate and move the examples, their pages and one test
  - Files: `src/ocx_sdk/_generated/**` and `generated-sha256` in `pyproject.toml` (regenerated), `tests/docs/examples/ci-lock-check.py`, `tests/docs/examples/hermetic-frozen.py`, `docs/guide/hermetic-ci.md`, `docs/guide/reproducible-ci.md`, `docs/guide/concepts/security.md`, `tests/integration/test_accept.py`
  - Covers: C-016, S-002, S-008
  - Details: `SDKGEN_SOURCE=<this repository's integrated tree> ocx exec -- task sdkgen:generate`.
    `LockArgs(no_pull=True)` becomes `LockArgs(pull=False)` in the two examples (`:17`, `:10`) and in
    the fences bound to them (`hermetic-ci.md:73`, `reproducible-ci.md:36`); the binding test fails
    when an example and its fence differ. `no_probe=True` at `test_accept.py:125` becomes
    `probe=False`. `security.md:120,122` describe `no_verify` in prose: reword to `verify=False` and
    the three cases. `site/` is generated from `docs/` and is not edited. Test:
    `ocx exec -- task test:unit`.
- [ ] **Step SDP.2:** Prove the types refuse the old and the wrong spelling
  - Files: `tests/typing/negatives.py`
  - Covers: C-016, S-005, S-008
  - Details: Add two calls the type checker must refuse: `EnvArgs(lazy_mode="nevr")` and
    `LockArgs(no_pull=True)`. The file runs with `reportUnnecessaryTypeIgnoreComment = "error"`, so a
    call the checker accepts fails the gate. Test: `ocx exec -- task types`. Report what
    `ocx exec -- task api:check` says about the removed fields.
- [ ] **Step SDP.3 (after the merge and the canary image):** Move the pin
  - Files: `pyproject.toml`, `ocx.toml`, `ocx.lock`
  - Covers: C-016
  - Details: `ocx exec -- task sdkgen:repin IMAGE=<canary image>@sha256:<digest>`, regenerate
    without `SDKGEN_SOURCE`; the tree and the digest must not change. `task sdkgen:check` and
    `task sdkgen:digest-check` pass. The pull request closes the issue.

#### Order SDR: ocx-sdk-rust (issue from ISS.1)

- [ ] **Step SDR.1:** Regenerate and move the three call sites and one doctest
  - Files: `src/generated/**` (regenerated), `tests/api.rs`, `tests/integration/child.rs`, `src/surface.rs`
  - Covers: C-017, S-002, S-008
  - Details: `SDKGEN_SOURCE=<this repository's integrated tree> ocx exec -- task sdkgen:generate`.
    `with_no_verify(true)` at `tests/api.rs:21,23` becomes `with_verify(false)`;
    `with_no_probe(true)` at `tests/integration/child.rs:168` becomes `with_probe(false)`. The
    `compile_fail,E0451` doctest at `src/surface.rs:277-284` names both fields: drop `no_verify`
    (else E0560) and write `verify: None` (else E0308), so it reports E0451 alone. Test: `ocx exec -- task test:unit`, then
    the doctest and compile-fail tasks named in that repository's `AGENTS.md`.
- [ ] **Step SDR.2:** Prove a string is no choice value
  - Files: `src/surface.rs`
  - Covers: C-017, S-005
  - Details: Add a `compile_fail,E0308` doctest that passes a string to a choice setter. Report what
    `ocx exec -- task rust:semver` says about the removed setters.
- [ ] **Step SDR.3 (after the merge and the canary image):** Move the pin
  - Files: `Cargo.toml`, `ocx.toml`, `ocx.lock`
  - Covers: C-017
  - Details: Set the record at `Cargo.toml:53` to the canary image, update the lock, regenerate
    without `SDKGEN_SOURCE`; the tree must not change. `ocx exec -- task sdkgen:check` passes. The
    pull request closes the issue.

### Integration and review

- [ ] JV, PY and RS merged, each as one merge commit. The file sets are disjoint, so a textual
  conflict is a bug of the plan and goes back to the orchestrator.
- [ ] INT, one commit: regenerate the three goldens with
  `cargo run -q -p ocx_sdkgen -- --lang <java|python|rust> --out crates/ocx_sdkgen/tests/golden/<lang>`.
  `git status` then shows 16 added files under `tests/golden/java/sh/ocx/sdk/` and modified files
  only under `tests/golden/`; no file is deleted. A changed `Argv.java`, `wire.py` or `wire.rs` stops
  the step, because no runtime template may move.
  Commit subject: `chore(sdkgen): regenerate the three SDK goldens for the new argument shapes`
- [ ] Integration gate, concurrent with the review:
  - `cargo test -p ocx_sdkgen` and `cargo test -p ocx_sdk_consumer` (whole crates, no filter).
  - `ruff check` and `ruff format --check` over `crates/ocx_sdkgen/tests/golden/python` and
    `crates/ocx_sdkgen/tests/python`, as `basic-repo.yml:150-152` runs them.
  - `git diff --stat <base> -- crates/ocx_schema/tests/golden crates/ocx_schema/contract` is empty.
  - `git grep -nE "with_no_(pull|purge|verify|consent|pinned|probe|referrers|keep_tag|completion|hook|dependencies|bin_scan|rekor_upload|vendor_patches)\b|withNo(Pull|Purge|Verify|Consent|Pinned|Probe|Referrers|KeepTag|Completion|Hook|Dependencies|BinScan|RekorUpload|VendorPatches)\b" -- crates/ocx_sdk_consumer crates/ocx_sdkgen/tests website` prints nothing.
  - `task contract:lint`, then `task verify:scoped --force`.
- [ ] `/hex-review` over the landed range.
- [ ] Documentation: one sentence at `.claude/artifacts/adr_ocx_interface_contract.md:321`, saying
  that `ocx-sdkgen` reads `overrides` to lower a pair. No website page shows a changed call
  (`integration/java.mdx` uses a constructor only).

## Rollback Plan

1. Revert the merge commits of JV, PY, RS and the INT commit; the goldens return with the revert.
2. In each SDK repository delete the local branch; nothing was pushed. Close the three issues.
3. Verify with `cargo test -p ocx_sdkgen` and `cargo test -p ocx_sdk_consumer`.

## Risks

| Risk | Mitigation |
|------|------------|
| An SDK repository's drift check is red in CI until its pin moves, and the pin needs a canary image built from `main`. | The orders prove the change locally through `SDKGEN_SOURCE`; the pin step is last and waits for the merge. The pull requests of the SDK repositories open after it. |
| `api:check`, `rust:semver` or the Java API baseline blocks on the removed setters. | Nothing is released (owner statement). Each order reports the outcome; a baseline update follows that repository's own rule. |
| A later `cli.json` adds `--no-X` beside a lone `--X`: the generated field turns from two states into three and an explicit `false` starts to send `--no-X`, with no compat gate signal. | Open question 3. The regeneration diff of each SDK repository shows the change. |
| A Rust variant named `None` or `Default` confuses a caller that glob-imports the enum. | The enum is used by path in every generated doc example; the name follows the wire value by rule. |
| A value the CLI accepts as an alias cannot be expressed. | It was refused before this plan too; listed as out of scope. |
| Between the contract wave and its pipeline an emitter sends no `--no-X`, and the golden guards are red until INT. | Stated at the contract wave and under "Shippable after wave"; nothing is generated for a consumer before INT, and no step reads a golden guard as a verdict. |

## Notes

### Owner actions

- Answer the three open questions, or approve: an approval takes the three recommendations.
- After `/hex-finalize`: merge the pull request of this repository. The canary `sdkgen` image
  follows from `main`; the three pin steps and the SDK pull requests come after it.

### Deferred finding of the plan review

- The changes are marked breaking (`compat=breaking`, `!` in three subjects) on the owner's statement
  that no SDK and no 0.7.0 is released. `AGENTS.md` lets 0.7.x only add. If a release precedes the
  merge, the owner rules again.

### Decisions of review call 1

- Generation failures are values, never panics. The two checks an emitter cannot report (one id
  with two choice sets, C-003; a bare setter whose name equals a sibling's, C-013) run in
  `ir::load` and return an `IrError`. `choice_types` stays a function over the lowered `Ir`
  (C-003) and is infallible there, so no emitter unwraps, expects or defaults its result.
- A required flag is never bare: the rule is part of C-002 in the lowering, not of one emitter.
- The pair doc (C-004) ends every help segment with sentence punctuation. Its unset sentence
  says only that the choice is left to ocx: it names neither a default (a help text often ends
  with that word) nor configuration or environment (many pairs have no such setting). No emitter
  cuts the three state sentences.
- The plan's bare spelling per language (`withCi()`, `ci=True`, `with_ci_bare()`) stands; only the
  wording of the three docs is aligned.
- The sentence on what `ocx-sdkgen` reads from `cli.json` goes where
  `adr_ocx_interface_contract.md` describes the generated command layer, not at line 321, which
  describes `surface.json`.
- `tests/python/run.py` has no per-module test floor; it predates this plan and is out of its
  range (deferred).
- A pair doc is written whole in all three languages. The Rust emitter's four-line doc cap does
  not apply to it: a capped help ended mid-thought in front of the three state sentences.
- The Java pair doc names the third state `unset`; Rust and Python name it `None`.
- The three "no negative side" tests are end-to-end pins over the real documents (lowering plus
  emitter); each says what turns it red.
- Two values of one choice set that lower to the same variant name, or to none, are refused when
  the documents load, beside the two clashes above.
- The generator writes ocx's help texts as they are: a tag that both sides of a pair carry, or a
  help that ends in "The default.", is not rewritten (deferred, a matter of the help texts).
- A choice flag whose values are all hidden has no rule yet; no flag of the contract is one
  (deferred).
- Review call 1 ended "Needs Work" after its two fix rounds, with three findings at warn and three
  at suggest, all in the doc code of the Rust and Python emitters. They go to one more fix pass and
  review call 2. The change to `adr_ocx_interface_contract.md` (line 429) was read by the
  documentation seat and is left for a human to confirm (deferred gate finding).
- Review call 2 ended "Approve" in its second round, at `02efe5713`, with the integration gate green
  and every contract and scenario id met. Three findings at suggest stay open: no Java test reads the
  `Sets <id>.` fallback of a plain argument with an empty help; the Rust test over every pair's whole
  help reads a non-empty set and not the 45 pairs; `rustdoc_text` collapses a three-character code
  fence once, so a run of seven or more tildes or backticks still leaves one. The cross-model review
  did not run in either call (no second harness in the session).
- Step ISS.1 and the three consumer orders (SDJ, SDP, SDR) are deferred: the run that executed this
  plan had no grant to act in the three SDK repositories. Each order is held, with the ISS.1 issue
  text, in one issue on `ocx-sh/ocx`, ready to move.

### Issue links

Deferred to `ocx-sh/ocx`, one issue per SDK repository, each holding the ISS.1 issue text and that
repository's work order:

- `ocx-sdk-java`: [ocx-sh/ocx#875](https://github.com/ocx-sh/ocx/issues/875)
- `ocx-sdk-python`: [ocx-sh/ocx#876](https://github.com/ocx-sh/ocx/issues/876)
- `ocx-sdk-rust`: [ocx-sh/ocx#877](https://github.com/ocx-sh/ocx/issues/877)
