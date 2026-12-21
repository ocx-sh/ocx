# Research: negatable flags in typed CLI wrappers and SDK generators

## Metadata

**Date:** 2026-12-21
**Domain:** cli
**Triggered by:** discussion `.agents/discussions/sdkgen-paired-flag-tristate.md` (shape of a paired `--flag` / `--no-flag` switch in generated SDKs)
**Expires:** 2027-06-21

## Direct Answer

Shapes: (A) two booleans, (B) one nullable boolean, (C) one three-value enum,
(D) other. Nine examples found; no two model the pair identically.

- **A:** no direct example of a generated pair. Pulumi Go `optup` has plain
  `bool` fields with no-arg constructors and no negated option, which is
  affirm-only, not A. <https://pkg.go.dev/github.com/pulumi/pulumi/sdk/v3/go/auto/optup>
- **B:** five. Click `default=None` <https://click.palletsprojects.com/en/stable/options/>;
  argparse `BooleanOptionalAction` <https://docs.python.org/3/library/argparse.html>;
  Pulumi Go `*bool` (`ShowSecrets`, `RunProgram`); Pulumi .NET `bool?`; kong's
  pointer rule <https://github.com/alecthomas/kong>.
- **C:** one or two, build tools only. Buck `TriState` TRUE/FALSE/UNSPECIFIED
  <https://gerrit.googlesource.com/buck/+/gerrit-stable-2.11/src/com/facebook/buck/util/TriState.java>;
  Bazel tristate options <https://bazel.build/reference/command-line-reference>.
- **D:** terraform-exec option constructors take an explicit bool
  (`Lock(bool)`, `Refresh(bool)`); unspecified means the option is not passed.
  <https://pkg.go.dev/github.com/hashicorp/terraform-exec/tfexec>

## Key findings

**Unspecified.** Click yields `None` only when `default=None` is set on
purpose; otherwise `False`. Typer generates `--no-x` for booleans
<https://cyclopts.readthedocs.io/en/latest/vs_typer/flag_negation/README.html>.
AWS CLI keeps `--no-dry-run` to state the default explicitly
<https://docs.aws.amazon.com/cli/latest/userguide/cli-usage-parameters-types.html>.

**Contradictory input.** clap has no built-in negation; the workaround is a
hidden `no-x` with `overrides_with`, last one wins
<https://github.com/clap-rs/clap/issues/815>,
<https://jwodder.github.io/kbits/posts/clap-bool-negate>. A can represent
both-true; B and C cannot.

**Default flips.** No source. Inference only: B and C survive a flipped tool
default because unset omits the flag. usage-spec keeps `default` separate and
does not count it as explicit <https://usage.jdx.dev/spec/reference/flag>.

**Idiom.** Python `bool | None` is established (Click, argparse). Rust
`Option<bool>`: no sourced typed consumer found. Java: picocli
`negatable = true` <https://picocli.info/#_negatable_options>; no official
`Boolean` vs `boolean` guidance found.

**Pairing as metadata.**

| Format | Field | Note |
|---|---|---|
| usage-spec | `negate="--no-color"` on the flag | <https://usage.jdx.dev/spec/reference/flag> |
| kong | `negatable:""` on `bool` | pointer separates zero from no value |
| cyclopts | `negative`, `negative_bool` | |
| clap | none | maintainers: a negation cannot be reliably detected from a `no-` prefix (issue 815) |
| Fig specs | none | `exclusiveOn`, `dependsOn` only |
| pflag | none | `NoOptDefVal` is a bare-flag value, not negation |

Google AIP-149 reserves `optional` for integers and floats, not bools
<https://google.aip.dev/149>; that cuts against a nullable bool in a proto3
schema.

## Negative

- Bazel `TriState.java` returned 404; the Buck source is a 2.11-era snapshot.
- No Pulumi Python or Java `--no-refresh` pair found; Fig and OpenCLI have no
  negation field; clig.dev is silent on negation.
- Not covered: docker-java, GitPython, JGit, go-git, Gradle Tooling API,
  botocore boolean shapes, Cobra.
- Several sources are Q&A threads or old snapshots; re-verify before citing in
  an ADR.

## Leads

- botocore service-model JSON and its `--no-` generation: a metadata-driven
  precedent.
- clap `ArgAction::SetTrue` with `overrides_with` and `Option<bool>` derive
  tests.
- picocli `Boolean` field behaviour: needs a local test.
