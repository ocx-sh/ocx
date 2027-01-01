# Discussion: Declare the platforms a tool is needed on in ocx.toml

State: handed-off → plan · Updated: 2026-12-31
Ratified: 2026-12-31 → plan
Settled: 28 settled, 9 tentative, 1 open
Confidence: the owner typed yes to eighteen restated items on 2026-12-31 and asked in the same message for rules in place of command lists; research and a three-seat council dated 2026-12-31; the behaviour of today's ocx was run where the text says so, nothing of the design was built.

## Intent

From GitHub issue ocx-sh/ocx#896: a project cannot say that a tool is only needed on some platforms. If one
tool in the selected scope has no build for the host, the whole scope fails to compose, including tools that
do have a build. Failing is a good default, because a missing tool should not go unnoticed. What is missing
is a way to say that the gap is expected.

This repository hit the same thing in ocx-sh/ocx#719: `pnpm` has no `darwin/amd64` build and `agg` has no
`windows/arm64` build, so `ocx env` at the repository root exits 78 on those hosts.

## Non-goals

- A different version or package per platform (ocx-sh/ocx#142 describes such cases). The chosen form should
  leave room for it.
- The silent prompt hook when a tool without a list has no host build (ocx-sh/ocx#906).
- A root `platforms` key as the default for every tool. It would skip the whole toolchain on an unlisted host
  with exit 0. (Owner, 2026-12-31: "just not make a" pile of features; the agent read this as leaving it out.)
- A flag on `ocx add` for the list.
- An exclude list, or `!` values, beside the include list. A leading `!` is a parse error, so it can be added later.

## Requirements

- [settled · human] On a host the declaration excludes, every command that composes a whole scope skips
  the tool.
- [tentative · human] On a host the declaration covers but that has no build, the current error stays.
- [settled · human] Asking for a skipped tool by name fails and says that `ocx.toml` excludes it here.
- [settled · human] `ocx status` shows the tool as skipped.
- [settled · human] The same syntax works in `[group.<name>.tools]`.
- [tentative · human] The plain string form keeps its meaning: needed everywhere.
- [settled · human] A project can name the platforms its lock must cover, libc included, and `ocx lock`
  enforces it.

## Decisions

- [settled · human] The declaration sits on the tool entry as an inline table:
  `asciinema = { package = "ocx.sh/asciinema/asciinema:latest", platforms = ["linux", "darwin"] }`. Rejected:
  a `platforms` key under `[package."<id>"]`, because two groups could not differ and it sits away from the
  tool. (Owner, 2026-12-31.)
- [settled · human] It is an allow-list: the platforms the tool is needed on. Rejected: a deny-list, both
  forms together, and an `optional` flag, which would hide a publisher dropping a platform. (Owner, 2026-12-31.)
- [settled · human] It ships in 0.7.0, so every release with frozen interfaces reads the form. (Owner,
  2026-12-31.)
- [settled · human] `platforms` is part of `declaration_hash`, only for entries that carry it, so the hash of
  a project with plain strings does not change. Reason: rules_ocx caches its tool list under the text of
  `ocx.lock` and not of `ocx.toml` (`ocx/private/facts.bzl`, origin/main a58283e), so an unhashed edit would
  leave the hub with the old tool list. This replaces the first position, which kept it out of the hash. The
  cost is one `ocx lock` per edit; no identifier changed, so no tag re-resolves. (Owner, 2026-12-31.)
- [settled · human] There are two keys with two jobs. `platforms` on a tool is a filter: the tool is used on
  those platforms and skipped on every other one, even when a build exists there. A root key,
  `required-platforms`, names the platforms the lock must cover; it never skips anything, and a platform it
  does not name behaves as today. Only the tool key ever skips. The owner called that "an important
  distinction". (Owner, 2026-12-31.) Rejected: "use when a build exists, else skip", because it flips without a
  message when a publisher drops the build.
- [settled · human] The root key is called `required-platforms`: the list is a minimum and a project may
  support more. uv uses the words the same way: `environments` ("supported environments") restricts,
  `required-environments` is a minimum (docs.astral.sh/uv, read 2026-12-31). Rejected: `supported-platforms`,
  which sounds like the complete list; `target-platforms`, `lock-platforms`, and `platforms` at both levels
  with two meanings. The owner used the name without a separate yes.
- [settled · human] A value in `required-platforms` is a full platform in the spelling of `ocx.lock`, for
  example `linux/amd64+libc.glibc` or `windows/amd64`. It means that `ocx pull -p <value>` finds a build for
  every tool that belongs there, so it uses the existing rule (`is_compatible` in
  `crates/ocx_oci/src/platform.rs`) and needs no new one. Plain `linux` is refused.
- [tentative · agent] For a required value without a libc that fails only because the builds need one, the
  message suggests the value with the libc. Measured:
  `ocx pull --dry-run -p linux/amd64 bazel` fails in this repository and `-p linux/amd64+libc.glibc` works.
- [settled · agent] A value in a tool's `platforms` is `os[/arch][+feature,...]`, the platform spelling with an
  optional architecture: `linux`, `windows/amd64`, `linux+libc.glibc`. A part that is left out is not compared;
  a named feature must be present on the target platform. First limited to `os` and `os/arch` (owner,
  2026-12-31); the owner then asked whether features belong there too. Reason for yes: Alpine is the problem of
  ocx-sh/ocx#896 again. Measured in this repository, `ocx pull --dry-run -p linux/amd64+libc.musl` exits 78
  because `bazel` has no musl build, and without a feature value nobody could mark that as expected. A CPU
  variant is refused, because a host never reports one.
- [settled · agent] In both lists an unknown name is a parse error, `macos` is answered with a hint to
  `darwin`, and an empty list is a parse error. A feature other than `libc.glibc` and `libc.musl` counts as
  unknown for now: `crates/ocx_oci/src/host_capabilities.rs` detects no other on a host, so a tool listed with
  one would be skipped everywhere, and a typo would do the same without a message.
- [settled · human] `ocx lock` checks a tool against the required platforms its own list admits, in every
  group. A tool's list narrows the required platforms and does not replace them, so
  `platforms = ["linux"]` still has to have a build for a required `linux/amd64+libc.glibc`.
- [tentative · agent] An `any` build covers every required platform.
- [settled · human] `required-platforms` is part of `declaration_hash` when it is set, like a tool's
  `platforms`. A lock whose hash matches was then written by a command that checked the required platforms.
  This replaces the agent's first position, which kept it out to save one `ocx lock` per edit; the owner
  objected that it allows an invalid lock. (Owner, 2026-12-31.) Order and duplicates in either list do not
  change the hash.
- [settled · human] Neither key changes what `ocx.lock` records. A tool with a list is still locked for every
  platform its image index offers, as `.claude/artifacts/adr_per_platform_lock_pinning.md` requires; only
  entries for an operating system or architecture ocx does not know are left out, as today. (Owner asked for
  this on 2026-12-31.)
- [settled · agent] The filter is applied against the target platform (`--platform` where a command has it),
  not the host. Otherwise `ocx env -p`, `ocx vendor -p` and rules_ocx disagree.
- [settled · agent] `{ from = "default" }` takes over the list of the `[tools]` entry. A `platforms` key
  beside `from` is refused.
- [settled · agent] With the same tool in two selected groups, each entry is filtered first; the tool is
  composed when any selected entry needs it.
- [settled · agent] No `ocx add` flag for the list in the first version. `add`, `remove`, `update` and
  `upgrade` keep the table as written; today `sync_bindings` in `crates/ocx_project/src/document.rs` would
  flatten it to a string.
- [settled · human] The refusal is a rule about the lock and not a list of commands: ocx never writes a changed
  `ocx.lock` that misses a build for a required platform. The command exits 78, writes nothing, `ocx.toml`
  included, and names tool, version and platform. The way out is an older version, a shorter
  `required-platforms`, or a list on the tool. (Owner, 2026-12-31: the concept "rather than explicit commands",
  so that a new or an overlooked command is covered.) The check belongs into the commit in
  `crates/ocx_project/src/mutation.rs`, beside the one that already refuses a lock whose hash differs from
  `ocx.toml`: every changed lock passes through it. `ocx pull` saves the lock too, but byte-identical. Rejected:
  write with a warning, and write then exit 78. Accepted cost: one dropped build holds back an update of the
  other tools.
- [tentative · agent] The rule has no exception for `ocx remove`. Removing the tool that causes a gap leaves a
  complete lock and passes; removing another tool while a gap exists (after a merge, or after an edit of
  `required-platforms`) is refused. The approved list said "`ocx remove` is never refused"; the agent read the
  owner's note as dropping that exception.
- [settled · human] The skip is a rule as well: every command that builds a set of tools for a platform applies
  the filter. `.agents/research/research_tool-platform-filter-codebase-recon.md` lists the paths known today;
  several do not go through `select_tool_set` in `crates/ocx_project/src/compose.rs`.
- [settled · human] Only `required-platforms` refuses, and a tool's `platforms` only skips. Without
  `required-platforms`, `ocx lock` checks no platform, as today. (Owner, 2026-12-31: "required platforms is
  refuse and the tools platform is skip".)
- [settled · agent] `ocx lock --check` exits 88 when either list was edited without a new lock. With a matching
  hash it also compares the required platforms with the lock, offline, and exits 78 with a slug of its own on a
  gap. That second check stays needed for merges: one branch edits `required-platforms` and locks, another runs
  `ocx update` and loses a build. Git merges the two lock files without a conflict (tried with
  `git merge-file` on a copy of this repository's lock), and the hash matches.
- [settled · agent] `ocx pull` prints one line that names the skipped tools, and `ocx status` marks them, in
  `--format json` as well. `exec`, `env` and the shell hook print nothing. mise, aqua, pixi and devbox name no
  skipped tool at all; users report both skips nobody noticed and a warning on every command.
- [settled · agent] A skipped tool asked for by name (`ocx exec asciinema -- …`) exits 78 with a slug of its
  own. A bare command that is not found keeps exit 65 and adds the reason.
- [settled · agent] In code, a tool value is a type of its own, `PlatformFilter { os: OperatingSystem, arch:
  Option<Architecture>, os_features: Vec<String> }`, new in `crates/ocx_oci/src/platform/`, with `admits(&self, target: &Platform) -> bool`.
  It follows `VersionSpec::admits` in `crates/ocx_package/src/version_spec.rs`. `Platform` cannot hold it,
  because its `arch` is not optional. `OperatingSystem` and `Architecture` are closed enums, so unknown names
  fail to parse without extra code. A `required-platforms` value is a plain `Platform`, compared with the
  existing `is_compatible(required, offered)`. The owner chose the name `PlatformFilter`
  over `PlatformSpec` (2026-12-31).

## Assumptions

- [tentative · agent] A project-wide default filter can be added as a root key later. The cost is that an
  older 0.7 release rejects a file that uses it, as for every new key in `ocx.toml`.

## Success criteria

- [tentative · agent] In this repository, `ocx pull` and `ocx env` succeed on `darwin/amd64` and
  `windows/arm64` once the tools without a build there carry a `platforms` list.
- [tentative · agent] A publisher that drops a required platform is noticed by `ocx update` or by
  `ocx lock --check` in CI, and not by a colleague on that platform.
- [tentative · agent] The hash of a project that uses neither key does not change.

## Open questions

- [NEEDS CLARIFICATION: What does rules_ocx do when every tool is skipped for one platform?]
  Recommended: an empty tool list for that platform and no error — to be tested against a build that has the
  key, since no released ocx reads it.

## Threads

- **A listed platform without a build (closed).** Council of three seats, 2026-12-31: all wanted the offline
  check; premortem and operability preferred a warning on the writing commands, simplicity a refusal. The owner
  chose the refusal.
- **One key or two (closed, see Decisions).** The path was: one root list with the same meaning as the tool
  list, then two meanings under one word, then two words.
- **A root `platforms` as the default filter (closed, see Non-goals).** Run with uv 0.12.5 on Linux: a project
  with `environments = ["sys_platform == 'darwin'"]` fails in `uv sync` with exit 2, while a single dependency
  with the same marker is skipped with exit 0. pixi also fails for a whole environment. No tool that was run
  treats a project-wide list as a silent default.
- **Exclude after include (closed, see Non-goals).** Owner, 2026-12-31, "just thought": include first, then exclude, for example
  a support library for every platform without glibc. Two libc families exist, so an include list writes that
  as `["linux+libc.musl", "darwin", "windows"]`. The case it cannot express is a Linux machine that reports both
  glibc and musl, where the library would be loaded as well, and one that reports neither, where it would not.
  npm (`!win32`) and devbox (`excluded_platforms`) have an exclude form; no user request for one was found in
  the threads read. The agent recommends leaving it out. A leading `!` is a parse error, so the form stays free
  and can be added later, at the cost that an older 0.7 release rejects the file.
- **Silent prompt hook (closed, out of scope).** Filed as ocx-sh/ocx#906. Reproduced on Linux with bash:
  one tool without a host build removes all project tools from the shell with no message; the global tools
  stay. (Owner chose a separate issue, 2026-12-31.)

## Verification

Each case is an acceptance test through the binary, and has to be seen failing before the change.

- Skip: with a tool listed for another platform and no build for the host, `ocx pull`, `ocx env` and
  `ocx exec -- <other tool>` exit 0 and the other tools work; `ocx pull` names the skipped tool; `ocx status`
  marks it in plain and JSON output. The same with a build for the host: still skipped.
- By name: `ocx exec <skipped tool> -- …` exits 78 and names `ocx.toml`.
- Unchanged: a plain string without a host build still exits 78 with `no_host_platform_manifest`; the
  `declaration_hash` corpus in `crates/ocx_project/src/` stays byte-identical.
- Refuse: with a required platform that has no build, each command that changes the lock exits 78 and leaves
  `ocx.toml` and `ocx.lock` byte-identical, at least `ocx lock`, `ocx add`, `ocx update` and `ocx upgrade`;
  `ocx lock --check` exits 78 offline. `ocx remove` of the tool with the gap succeeds. One unit test on the
  commit in `crates/ocx_project/src/mutation.rs` proves the rule without naming a command.
- Lock content: adding a `platforms` list changes only `declaration_hash` in `ocx.lock`; the tool's platforms and
  digests stay byte-identical.
- Stale: an edit of `required-platforms` or of a tool's `platforms` without `ocx lock` gives 88 from
  `ocx lock --check` and 65 `lock_stale` from `ocx pull`; reordering a list gives neither.
- Narrowing: a tool listed for `linux` is checked against a required `linux/amd64+libc.glibc` and not against a
  required `windows/amd64`.
- Rewrites: `ocx add`, `ocx remove`, `ocx update` and `ocx upgrade` keep the inline table and its comments
  (`test/tests/test_project_toml_preservation.py` holds the existing cases).
- Libc: a tool listed for `linux+libc.glibc` is skipped with `-p linux/amd64+libc.musl` and used with
  `-p linux/amd64+libc.glibc`.
- Values: `macos`, `linux/x86_64`, an empty list, and `linux` in `required-platforms` are parse errors with a hint.
- rules_ocx: an edit of a tool's list changes the hub's tool list after `ocx lock`; every tool skipped for one
  platform gives no error.
- Contract: `crates/ocx_schema/tests/golden/project.json` and `reports.json` regenerated;
  `website/src/content/docs/reference/project-file.md` states which key skips and which one refuses.

## Research

- `.agents/research/research_tool-platform-filter-codebase-recon.md` — every command that picks a host build
  and what it does without one, reports, mutation code, hash users, integrations, host matching. Read from
  code, nothing was run.
- `.agents/research/research_tool-platform-filter-prior-art.md` — mise, aqua, pixi, devbox, Cargo, npm, uv,
  Bazel: syntax, values, lock behaviour, excluded hosts, complaints. Some cells are marked unverified.
- `.agents/research/research_tool-platform-filter-competitive.md` — mise 2026.12.22, aqua 2.66.7 and pixi
  0.87.0 run on Linux, devbox 0.23.3 from source: output on an excluded host, named requests, value grammar,
  two declarations of one tool, config rewrites.
- `.agents/research/research_tool-platform-filter-community.md` — 54 threads, mostly mise on GitHub: which tools
  lack which platform, silent skips, noisy warnings, refused locks. Nothing from Reddit, Hacker News or Lobsters.

## Related

- Issues ocx-sh/ocx#896, #895, #719, #142; pull request ocx-sh/ocx#905 (`use-version`)
- `.claude/artifacts/adr_project_toolchain_config.md` Decision 4, Amendments B1, D and H
- `.claude/artifacts/adr_per_platform_lock_pinning.md`, `.claude/artifacts/adr_interface_freeze.md`
