# ADR: How a project says where a tool is needed and what its lock must cover

## Metadata

**Status:** Accepted
**Status note:** The owner approved the decisions in the discussion on 2026-12-31; the rows under Sub-choices were added while planning and are open to objection.
**Date:** 2026-12-31
**Deciders:** repository owner
**Tier:** high
**Conventions:** follows
**Domain Tags:** data | integration
**Related:** [discussion](../discussions/tool-platform-filter.md) · [per-platform pinning](../../.claude/artifacts/adr_per_platform_lock_pinning.md) · [interface freeze](../../.claude/artifacts/adr_interface_freeze.md)
**Supersedes:** none
**Superseded By:** N/A

One-way door: medium

## Context

`ocx.toml` cannot say that a tool is needed only on some platforms (ocx-sh/ocx#896). When one tool of the
selected groups has no build for the host, `ocx pull`, `ocx env` and `ocx exec` exit 78, and the tools that do
have a build are lost with it. This repository meets that on `darwin/amd64` (`pnpm`) and `windows/arm64` (`agg`).

The opposite gap is silent. `ocx.lock` records whatever platforms the publisher offers, so a publisher that
drops a build is noticed by the first person on that platform and not by the person who ran `ocx update`.

`ocx.toml` is a frozen interface from 0.7.0 on. An older 0.7 release rejects a key it does not know, so a key
that arrives after 0.7.0 splits a team by its installed version.

## Decision Drivers

- A missing build stays an error unless the project says it is expected.
- A lock whose hash matches was checked against everything the project asked for.
- A project that uses neither key sees no change, its `declaration_hash` included.
- One rule in one place, so that a new command cannot forget it.
- Few features: no exclude list, no project-wide default filter, no `ocx add` flag.

## Industry Context & Research

**Research artifact:** `.agents/research/research_tool-platform-filter-prior-art.md`, `-competitive.md`, `-community.md`
**Key insight:** uv separates `environments`, which restricts, from `required-environments`, which is a minimum;
mise, aqua, pixi and devbox skip a tool without naming it, and their users report skips that nobody noticed.

## Considered Options

::::choice[Where does the project declare platforms?]{#decision}

:::option[Two keys: a list on the tool, a list at the root]{#o1 value=two-keys recommended=true}
Recommended, because skipping and requiring are two different statements and each key makes only one of them.

- Effect: a tool with a list is skipped on every other platform; a lock without a required build is refused
- Pro: the skip stands beside the tool, and two groups can differ
- Con: two words to learn
- Cost: every place that picks a build applies the list

```toml {title="ocx.toml"}
required-platforms = ["linux/amd64+libc.glibc", "darwin/arm64"]

[tools]
agg = { package = "ocx.sh/asciinema/agg:1.7.0", platforms = ["linux", "darwin"] }
```
:::

:::option[A list under the package settings]{#o2 value=package-table}
The existing `[package."<id>"]` table gets the list.

- Effect: a tool with a list is skipped, for every group that uses the package
- Pro: plain strings stay the only tool value
- Con: two groups cannot differ, and the list sits away from the tool
- Cost: every place that picks a build applies the list

```toml {title="ocx.toml"}
[package."ocx.sh/bazelbuild/bazel:9.2.0"]
platforms = ["linux", "darwin"]
```
:::

:::option[An optional flag on the tool]{#o3 value=optional-flag}
The tool is used where a build exists and skipped elsewhere.

- Effect: a missing build is never an error for that tool
- Pro: no platform names to maintain
- Con: a publisher that drops a platform goes unnoticed
- Cost: the smallest change

```toml {title="ocx.toml"}
[tools]
bazel = { package = "ocx.sh/bazelbuild/bazel:9.2.0", optional = true }
```
:::

::::

## Decision Outcome

**Chosen Option:** two-keys

**Rationale:** it is the only option in which a gap is either declared or an error, and in which the lock can be
checked before a colleague on another platform meets the gap.

### Consequences

**Positive:**
- One tool without a build no longer takes the other tools with it.
- A dropped build is found by the command that would write the lock, or by `ocx lock --check` in CI.

**Negative:**
- One dropped build for a required platform holds back an update of the other tools.
- An edit of either list needs an `ocx lock`; no tag re-resolves for it.

**Risks:**
- A command that reads the lock directly could compose a skipped tool. Mitigation: rendering, link healing and
  link lookup accept only the lock as one platform sees it, and the selection function takes the platform.

**Confirmation:** the acceptance cases of the discussion's Verification section, each seen red first.
Reversibility: one-way after 0.7.0, because published `ocx.toml` files will carry the keys.

## Sub-choices

| Axis | Chosen | Alternatives | Why |
|---|---|---|---|
| In-memory shape | a map of lists beside `tools` | a struct as the value of `tools` | far fewer call sites change, and `inherited` already works this way |
| `DECLARATION_HASH_VERSION` | stays 1 | 2 | an entry without a list hashes to the same bytes, so no lock goes stale |
| A libc feature on a system other than Linux | parse error | accepted | it would match no host, and the tool would vanish without a message |
| `any` in `required-platforms` | parse error | accepted | the value names a platform somebody works on |
| JSON of `ocx status` | a boolean `skipped` per tool | the whole list | the reader of the report asks for the effect; the list is in `ocx.toml` |

## Interface changes

::::interface-change[ocx.toml: platforms on a tool, required-platforms at the root]{#ic-toml surface=ocx-toml kind=added compat=compatible}
| Key | Value | Effect |
|---|---|---|
| `tools.<name>.platforms`, `group.<g>.tools.<name>.platforms` | `os[/arch][+feature,…]` list | skips the tool on every other platform |
| `required-platforms` | full platform list | refuses a lock that misses a build |

:::example[A tool without a build for the host]{#ex-skip mode=pseudo shape=cli}
```console
$ ocx pull
Skipped agg (not used on windows/amd64, see `platforms` in ocx.toml)
```
:::
::::

:::not-verified{#nv-1}
- No shipped code reads the keys yet; the plan ties every example to the step that writes its test.
:::

## Non-Functional Requirements

| Axis | Impact of this decision |
|---|---|
| Scalability | not affected |
| Availability | better: one missing build no longer blocks a toolchain |
| Latency | not affected: a string comparison per locked tool |
| Security | not affected: a list can only remove a tool from a set, never add one |
| Cost | not affected |
| Operability | better: `ocx status` and `ocx pull` name what is skipped |

## Contracts

### 1. Values

**C-1 Tool list.** A value is `os[/arch][+feature,…]`. A part that is left out is not compared; a named feature
must be present on the target. Variants, unknown names, `!` and an empty list are parse errors (exit 78).

**C-2 Required list.** A value is a full platform in the spelling of `ocx.lock`, compared with the existing
`is_compatible`. The list never skips a tool.

### 2. Rules

**C-3 Skip.** Every command that builds a set of tools for a platform drops the entries whose list does not
admit that target platform, before it compares groups. `{ from = "default" }` takes over the list.

**C-4 Refuse.** ocx never writes a changed `ocx.lock` that misses a build for a required platform the tool's own
list admits. The command exits 78 and writes neither file. `ocx lock --check` reports the same gap, offline.

**C-5 Hash.** Both lists are part of `declaration_hash` when present; order and duplicates do not count.

**C-6 Lock content.** Neither key changes which platforms `ocx.lock` records.

## Scenarios

| ID | Given | When | Then | Contracts | Test |
|---|---|---|---|---|---|
| S-1 | a tool listed for another platform | `ocx pull`, `ocx env`, `ocx exec -- other` | exit 0 without the tool | C-1, C-3 | `test_project_groups.py` |
| S-2 | a required platform without a build | `ocx lock`, `add`, `update`, `upgrade` | exit 78, both files unchanged | C-2, C-4 | `test_lock.py` |
| S-3 | either list edited, no new lock | `ocx lock --check` | exit 88 | C-5 | `test_lock.py` |

## Validation

- [ ] The acceptance cases of S-1 to S-3 pass, and each was seen red before the change
- [ ] The frozen `declaration_hash` corpus in `crates/ocx_project/src/hash.rs` is byte-identical
- [ ] A unit test on `MutationGuard::commit` proves C-4 without naming a command

## Open questions

None.

## Links

- `.agents/discussions/tool-platform-filter.md` holds the rejected names and the reasons in full

## Changelog

| Date | Author | Change |
|---|---|---|
| 2026-12-31 | Claude | Initial record of the approved discussion |
