# Research: platform-limited project tools, community threads

## Metadata

**Date:** 2026-12-31
**Domain:** packaging
**Triggered by:** behaviour of a per-tool platform list in a project file
**Expires:** 2027-06-30
**Status:** current
**Supersedes:** none
**Feeds:** `.agents/discussions/tool-platform-filter.md`

## Direct Answer

People report pain in both directions. Silent skips hid gaps until a teammate or CI hit them. Warnings for tools that were excluded on purpose were filed as bugs.
Most evidence comes from GitHub, and most of that from mise. Treat the weight accordingly.
Companion file: `research_tool-platform-filter-prior-art.md`. Its complaints are not repeated here.

**Method.** 54 threads opened (issue, pull request or discussion bodies with first comments, long ones truncated, plus one HN comment). Claims marked **[snippet]** rest on a search result only. **OLD** means before mid 2025.

## Key Findings

### 1. Who needs it: tool and missing platform

| Tool | Missing or special platform | Source (date) |
|---|---|---|
| swift (mise) | wanted on Linux only, Xcode used on Mac | [mise 15786](https://github.com/jdx/mise/issues/15786) (2026-11-16) |
| diffoci 0.1.8 | no Windows build | [mise 15930](https://github.com/jdx/mise/discussions/15930) (2026-11-20) |
| apko | no Windows build | [mise 14499](https://github.com/jdx/mise/discussions/14499) (2026-10-15) |
| hk 1.57.0 | no macOS x86_64 | [Sift 365](https://github.com/justin13888/Sift/issues/365) (2026-12-24) |
| knope; ryl | no Windows arm64; no Intel macOS | [repo-template 1464](https://github.com/postmodern-templates/repo-template/issues/1464) (2026-12-15) |
| pitchfork | no Linux musl, no macOS x64 | [mise 13099](https://github.com/jdx/mise/discussions/13099) (2026-09-11) |
| perl (relocatable) | no Windows | [mise 17075](https://github.com/jdx/mise/discussions/17075) (2026-12-17) |
| eza | no upstream macOS or Windows arm64 binary | [mise 17795](https://github.com/jdx/mise/issues/17795) (2026-12-29) |
| lychee 0.25.0 | no aarch64-apple-darwin | [mise 17759](https://github.com/jdx/mise/discussions/17759) (2026-12-28) |
| uv | no FreeBSD package | [mise 14748](https://github.com/jdx/mise/discussions/14748) (2026-10-20) |
| btop | Linux only in the aqua package | [mise 16394](https://github.com/jdx/mise/issues/16394) (2026-12-02) |
| mongodb 4.4 | no aarch64-darwin | [devbox 1557](https://github.com/jetify-com/devbox/issues/1557) (2023-10-13, OLD) |
| cloud-hypervisor in a devenv shell | Linux only, shell failed to evaluate on Mac | [msks 665](https://github.com/mcdonc/msks/issues/665) **[snippet]**, date not read |

### 2a. Silent skip or silent drop hid a problem

- "I ... only found out with a Windows user that this package couldn't be installed" [mise 14499](https://github.com/jdx/mise/discussions/14499) (2026-10-15).
- The fix says the lock "locked cleanly and only failed when a Windows user ran `mise install`" [mise PR 14500](https://github.com/jdx/mise/pull/14500) (2026-10-15).
- A version bump dropped platforms. "It exited 0 ... CI passed and the pull request could have been merged automatically" [mise 15929](https://github.com/jdx/mise/discussions/15929) (2026-11-20). Fixed.
- A failed foreign-platform solve erased the Linux entry, exit 0: "`linux-x64` is silently absent" [mise 11944](https://github.com/jdx/mise/discussions/11944) (2026-08-12).
- One user's global platform list removed macOS rows from a shared lock on plain install [mise 16646](https://github.com/jdx/mise/discussions/16646) (2026-12-09). Fixed.

### 2b. Warnings or errors that annoyed

- "every mise command in the project now prints a warning about swift, even though mise should just skip it there" [mise 15786](https://github.com/jdx/mise/issues/15786) (2026-11-16). The user moved the tool to a Linux-only config file.
- "I would appreciate if ... tools scoped for other platforms would be just completely omitted" [mise 6896](https://github.com/jdx/mise/discussions/6896) (2025-11-05). Same thread reports a follow-on warning in `mise current` (2026-08).
- "A warning I can't act on is also noise" [mise 16394](https://github.com/jdx/mise/issues/16394) (2026-12-02). Doctor recommended a backend that cannot install on that OS.
- Skip with a warning still broke a hook later: "skips committed with a warning, so the prek hook that runs it fails" [repo-template 1464](https://github.com/postmodern-templates/repo-template/issues/1464) (2026-12-15).
- Middle position the maintainer shipped: warn only when the user named the platforms; else stay quiet "since many tools legitimately lack a build". Exit code unchanged [mise PR 14500](https://github.com/jdx/mise/pull/14500) (2026-10-15).
- Adjacent, not platform: repeated "not in the lockfile" warnings on every call [mise 8663](https://github.com/jdx/mise/discussions/8663) (2026-03-20).
- A limit applied too widely: a registry OS limit on a name blocked a user alias to a different tool, "`apollo-ios is not available on linux`" [mise 17662](https://github.com/jdx/mise/issues/17662) (2026-12-27).

### 3. Lists going stale

These are mostly registry-side lists, not project-side ones. No report about a stale project-file list was found.

| Case | How noticed | How late |
|---|---|---|
| Publisher added a build; list did not allow it | `mise lock` warning | [committed, repo-template 1464](https://github.com/postmodern-templates/repo-template/issues/1464): registry fixed 2026-12-20, but the newest mise release still carried the old embedded registry |
| Tool works on Windows x64; registry says Linux only | user read the registry source | [eza, mise 17795](https://github.com/jdx/mise/issues/17795) (2026-12-29), age of restriction not stated |
| Publisher added Windows and Linux; entry still macOS only | install failed, "No matching asset" | [Mole, mise 16724](https://github.com/jdx/mise/discussions/16724) (2026-12-12), lag not stated |
| Old Rosetta fallback stayed after native arm64 existed | user read a URL in the lock file | [yq, mise 10994](https://github.com/jdx/mise/discussions/10994) (2026-07-14). Native build cited since v4.9.6, user ran 4.53.3 |
| Publisher dropped Intel macOS | install failed in CI | [octomind, aqua-registry 66706](https://github.com/aquaproj/aqua-registry/pull/66706) (2026-12-20): dropped in 0.73.0, fixed while testing 0.78.0 |

The reverse default also worries maintainers: an unset or OS-only value silently claims new platforms [aqua 1758](https://github.com/aquaproj/aqua/issues/1758) (2023-03-16, OLD, open).

### 4. When to check: lock, install, CI

Lock refused or failed because one platform had no build:

- "One unsupported platform stops the whole install" [mise 13099](https://github.com/jdx/mise/discussions/13099) (2026-09-11). Treated as a bug.
- Java musl gap failed the whole lock; maintainer: it "should be skipped, not fail the whole lock run" [mise 15264](https://github.com/jdx/mise/discussions/15264) (2026-11-02).
- One tool without a new macOS build blocked a whole grouped upgrade. The reporter says refusing is right, but the other updates should not wait [mise 17759](https://github.com/jdx/mise/discussions/17759) (2026-12-28).
- uv: a Windows-only package declared without a marker fails the solve for the macOS fork [uv 23271](https://github.com/astral-sh/uv/issues/23271) (2026-11-17, open). See also a claimed false positive [uv 18298](https://github.com/astral-sh/uv/issues/18298) (2026-03-05, open).

CI check:

- A team wanted the check in CI: "so a pull request fails if a lockfile would not work for `mise install --locked`". The check then flagged legitimate gaps and could not be satisfied [mise 15930](https://github.com/jdx/mise/discussions/15930) (2026-11-20). Fixed.
- A weekly native Intel CI leg was the only place a gap showed, and it "currently tests nothing" [Sift 365](https://github.com/justin13888/Sift/issues/365) (2026-12-24).

Gap found late or off the author's machine:

- Windows rows depended on who ran the lock and were "undone by the next refresh". Fix: commit the platform list to the project file [composio PR 5475](https://github.com/ComposioHQ/composio/pull/5475) (2026-11-19).
- Lock succeeds, sync fails on free-threaded Windows Python [uv 23239](https://github.com/astral-sh/uv/issues/23239) (2026-11-13, open).
- `pixi add` locked, then `pixi install` rejected the same lock on Windows (virtual package, not a tool filter) [pixi 7712](https://github.com/prefix-dev/pixi/issues/7712) (2026-12-14).
- A Linux-gated dependency still broke the solve from a Mac, because locking needed a host interpreter [pixi 6372](https://github.com/prefix-dev/pixi/issues/6372) (2026-06-16).

### 5. Naming confusion

- A user put a wheel tag, `manylinux_2_36_aarch64`, into `platform_machine` and got a no-solution error [uv 15310](https://github.com/astral-sh/uv/issues/15310) (2025-08-15, open).
- uv markers need `sys_platform == 'win32'` with `platform_machine == 'AMD64'` beside `darwin` with `arm64`, as in [uv 23271](https://github.com/astral-sh/uv/issues/23271). The thread does not complain about the spelling.
- Matching surprise: Windows arm64 also matches `windows-x64` selectors, so a registry cannot allow x64 alone [mise 17795](https://github.com/jdx/mise/issues/17795) (2026-12-29). Fixed by exclusion selectors.
- Publishers rename assets between `macos`, `darwin` and `win32`, which broke installs [mise 9453](https://github.com/jdx/mise/discussions/9453) (2026-04-28).
- Cross-host override trap: `os = "macos"` set on Linux locked a Linux Python under `macos-arm64` [mise 17351](https://github.com/jdx/mise/issues/17351) (2026-12-22). A bug, not a naming error.
- No report found of a user writing `darwin` where a tool wanted `macos`, or `amd64` for `x86_64`, and being skipped.

### 6. Different version per platform, or only skip?

Signs of demand for per-platform variation:

- One tool, two versions by OS, already written as a list: `dotnet = [{version="10.0.1", os=["windows"]}, {version="10.0.101", os=["linux","macos"]}]`. The cause is that backends number differently [mise 7352](https://github.com/jdx/mise/discussions/7352) (2025-12-17).
- Upstream tags releases per platform (`V1.76.0`, `V1.48.0-windows`, `V0.9.0-linux`) [mise 16724](https://github.com/jdx/mise/discussions/16724) (2026-12-12). The user wanted one entry to work.
- Same name, different source per OS: `"cargo:eza"` on macOS, `eza` on Linux [mise 6896](https://github.com/jdx/mise/discussions/6896) (2026-08 comment).
- Another architecture of the same package on one host [devbox 1557](https://github.com/jetify-com/devbox/issues/1557) (2023, OLD, open).
- Per-platform overrides for env, hooks and packages [devbox 3072](https://github.com/jetify-com/devbox/issues/3072) (2026-11-16, open).

Signs the other way:

- Most fixes seen are "same version everywhere, pick another backend or skip": perl moved to conda on Windows only, same `perl = "5.44"` [mise 17075](https://github.com/jdx/mise/discussions/17075) (2026-12-17).
- Sift asks to limit by `os` "the way the XcodeGen entry is limited", not for an older Intel version [Sift 365](https://github.com/justin13888/Sift/issues/365).
- The lychee reporter asks to hold the version back for all platforms, not to split it [mise 17759](https://github.com/jdx/mise/discussions/17759).

No thread was found where users asked for per-platform versions in place of skipping.

## Contradicting evidence against the prior-art file

- Prior art: mise fails at lock only for named platforms. New: before 2026-10 the gap was only a debug line, warning came with [PR 14500](https://github.com/jdx/mise/pull/14500). `mise lock --check` was also wrong for no-build platforms until [15930](https://github.com/jdx/mise/discussions/15930) was fixed.
- Prior art: OS-inactive tools are skipped. New: several commands still leaked them in 2026 (`current`, `lock`, locked-mode warnings) ([6896](https://github.com/jdx/mise/discussions/6896), [15786](https://github.com/jdx/mise/issues/15786)).
- Nothing new contradicts the finding that no user asks for a deny-list on a project tool filter. None was found here either.

## Limits

- Reddit refuses the search crawler. Nothing from Reddit.
- Hacker News (Algolia comment search) and Lobsters gave no on-topic thread. Lobsters search output was not readable.
- NixOS and Python Discourse searches gave no on-topic thread.
- The searches for moon, proto, asdf, just, Task and Homebrew gave nothing usable. Some repositories could not be searched. This is not proof of absence.
- Many mise threads have AI-written reports or replies.

## Sources

Linked inline with thread creation dates. All read 2026-12-31.
