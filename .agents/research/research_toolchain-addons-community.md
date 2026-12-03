# Research: Toolchain add-ons — community threads

## Metadata
**Date:** 2026-12-02
**Domain:** packaging
**Triggered by:** hex-discuss `toolchain-addons` — add-ons that derive editor settings, system dependencies and agent skills from package integrations
**Expires:** 2027-06-02

Method note: web search + page fetch only (no GitHub MCP, it failed to connect). Evidence tags: [F] = page fetched and read; [S] = search-engine snippet or summary only, not read in full; [U] = unverified. "Reports" counts are independent sources I found, which is small; absence of a count means one source. No Hacker News, Reddit or Lobsters thread was reached directly in any lane; treat community-sentiment claims as thin.

## Findings

### 1. Automatic execution

**Incidents: install scripts**
- Dependency lifecycle scripts are the dominant supply-chain vector in practitioner write-ups. Cited incidents: Shai-Hulud worm (Oct 2025), s1ngularity, Axios compromise (Mar 2026; malicious `plain-crypto-js` postinstall fetched RAT payloads), PostHog Shai-Hulud 2.0 postmortem. [F] https://semgrep.dev/blog/2026/rip-npm-postinstall-scripts-npm-v12-default-change ; [S] https://www.theregister.com/2025/11/28/posthog_shaihulud/ ; [S] https://snyk.io/articles/npm-security-best-practices-shai-hulud-attack . 4 independent write-ups agree on the mechanism; Semgrep and Register are vendor/press, not first-party postmortems except PostHog's own (via Register).
- Ecosystem response: pnpm 10 (Jan 2025) blocks dependency scripts by default, allowlist via `onlyBuiltDependencies` / `pnpm approve-builds`; Bun and Yarn PnP also block by default; npm 12 (July 2026) reportedly defaults `allowScripts` off and blocks git/remote deps. [F] semgrep URL above; [S] https://pnpm.io/settings/build ; [S] https://socket.dev/blog/pnpm-10-0-0-blocks-lifecycle-scripts-by-default . npm 12 claim rests on one source (Semgrep); not checked against npm changelog.
- Allowlist gaps: pnpm's allowlist was bypassed by git dependencies running `prepare` during fetch (CVE-2025-69264, fixed in 10.26). [S] https://osv.dev/GHSA-379q-355j-w6rj ; https://pnpm.io/blog/releases/10.26
- Complaint about the opt-in direction: pnpm "tries really hard to be incompatible with npm"; allowlists add maintenance and break packages needing build scripts. [S] one quote, from search summary of pnpm issue threads (https://github.com/pnpm/pnpm/issues/8952), not read.
- Claim that a later worm variant persists via IDE config and beats `--ignore-scripts`: single blog accounts, [U]. https://dev.to/kenimo49/shai-hulud-opens-your-ide-the-npm-worm-that-beats-ignore-scripts-43fb

**Incidents: run-on-`cd` tools**
- mise: advisories report code running on `cd` into an untrusted repo with no trust prompt: `.tool-versions` skipped `trust_check` in non-paranoid mode (CVE-2026-33646); a directory name containing `{{ exec(...) }}` ran in a cd hook; tab completion and `mise tasks`/`mise run` could trigger untrusted code (CVE-2026-55441). v2026.10.19 notes say help, shims, hooks, config writes and completion no longer trust a project without consent, and warn it is stricter. [S] https://db.fluidattacks.com/vul/FLAT-QESPG/ ; https://www.miggo.io/vulnerability-database/cve/CVE-2026-33646 ; https://advisories.gitlab.com/cargo/mise/CVE-2026-55441/ ; https://newreleases.io/project/github/jdx/mise/release/v2026.10.19 . Release-notes page is a mirror; version and dates not confirmed. 3+ advisory entries, but they derive from a small set of reports.
- direnv: trust gate is `direnv allow`, keyed on path + content hash. [S] https://github.com/direnv/direnv ; https://www.deployhq.com/guides/direnv . Gap: `use flake` in `.envrc` means `flake.nix` / `flake.lock` changes do not re-prompt; reporter wants re-prompt, commenter keeps a hash of `flake.nix` in `.envrc` as workaround. [F] https://github.com/direnv/direnv/issues/1244
- NixOS wiki advice: read `.envrc` from remote repos before `direnv allow`. [S] https://wiki.nixos.org/wiki/Direnv

**Trust-prompt fatigue**
- mise: one guide lists "a trust prompt on every cd" as a common complaint [S] https://www.deployhq.com/guides/mise ; GitLab GDK proposes auto-running `mise trust` to silence config warnings [S] https://gitlab.com/gitlab-org/gitlab-development-kit/-/issues/2801 . Normal mode trusts per config root; paranoid mode hashes content so every edit re-prompts. [S] https://mise.jdx.dev/paranoid . `mise run`/`install` auto-trust the active config [S] https://mise.jdx.dev/cli/trust.html . Count of independent fatigue reports: 2 weak ones.
- General "approval fatigue is itself a hole" commentary, aimed at AI-tool hooks, not toolchain managers: [S] https://spin.atomicobject.com/permission-fatigue-claude-code/ ; https://www.harness.io/blog/ai-coding-assistants-the-approval-that-never-ends

**Surprise slowness on `cd` / prompt**
- mise `activate` runs a hook every prompt; docs say a few ms when nothing changed. PR #7073 reports 40-60 ms to 8-10 ms for the no-change case "addressing reports of slow mise activate" (no reports linked; CI bench in the PR showed ~19 ms both ways). [F] https://github.com/jdx/mise/pull/7073 . PR #7312 adds `hook_env.cache_ttl` / `chpwd_only` for NFS users with multi-second delays (issue #2164, not read). [S] https://github.com/jdx/mise/pull/7312 ; https://mise.jdx.dev/troubleshooting.html
- direnv slowness: no complaint threads found; maintainers claim single static binary is unnoticeable; slowness comes from slow `.envrc`/stdlib. [S] https://github.com/direnv/direnv

**Hooks that failed silently / stale state**
- Uninitialized git submodule holding agent skills: symlink points at nothing, skill fails to load without clear error. [S] https://www.ssdnodes.com/learn/share-agent-skills-across-repos (1 vendor blog)
- `skills remove` does not update lock file, leaving stale entries. [S] https://dev.to/toyama0919/managing-ai-agent-skills-with-npx-skills-a-practical-guide-2an8
- Hard links used for rule sync "silently break when a tool replaces a file instead of editing it in place." [F] https://dev.to/pederaa/how-to-sync-cursor-rules-claudemd-and-agentsmd-across-projects-without-config-drift-23f8 (plus a commenter who hit it once).

**Hooks praised**
- Reasons given for per-prompt hooks: avoids per-tool-call shim latency (mise docs note `--shims` shifts cost to each call); direnv unload on leaving directory. [S] https://mise.jdx.dev/troubleshooting.html ; https://mise.jdx.dev/faq . Practitioner praise threads (HN/Reddit) not reached. One HN comment says tools installed in `$HOME` without sudo limit malicious-code damage: [S] https://brianlovin.com/hn/44414987 (not read, secondhand).
- RuleSync run in `postinstall` so "every checkout gets current rules automatically." [F] pederaa dev.to URL above.

**Explicit `sync` / `generate` commands: forgotten or preferred?**
- Forgotten/absent: Vercel `skills`: lock file is an update database, not a manifest; `update` skips skills missing from disk; no "install from lock" command; fresh clones and CI "get zero value"; issue #283 ~58 thumbs-up, 10 comments, closed "not planned" as duplicate of #549 (open, PR #564). Users "forced to commit all our skill installations" (compared to committing `node_modules`). [F] https://github.com/vercel-labs/skills/issues/283 ; https://github.com/vercel-labs/skills/issues/549 . `experimental_install` exists but omits Claude Code symlinks (per commenters).
- Preferred: APM `apm install` follows the lockfile and fails if `apm.yml` and lockfile disagree; `apm update` is a separate step. [S] https://microsoft.github.io/apm/concepts/how-apm-works/ . "Preferred" is the design, not a user report.
- Git hooks to re-run sync on pull/checkout/rebase are used by one setup-script author. [S] https://dev.to/wu_kun_a21099fda19f1d5a09/i-wrote-the-same-ai-instructions-6-times-then-i-built-a-sync-engine-to-stop-3ihb (summary text; not read)
- nix-direnv offers `nix_direnv_manual_reload`: it only warns "cache is out of date" and asks for `nix-direnv-reload` (explicit refresh option deliberately offered). [S] https://github.com/nix-community/nix-direnv

### 2. Generated editor settings

- Commit vs ignore is split with no standard. Commit camp: share settings, "sensitive paths aside" [S] https://spin.atomicobject.com/vscode-workspace-settings/ ; https://dev.to/jolodev/dont-gitignore-vscode-cnh . Ignore + commit a `settings.sample.json` template [S] https://bobbyhadz.com/blog/what-is-vscode-folder . Ignore whole folder [S] https://dev.to/thebuzzsaw/why-are-these-the-gitignore-rules-for-vs-code-3p03 . 5+ sources, all blogs/Q&A.
- Overwrite friction: a Pants contributor gitignored `.vscode` because a committed file would overwrite personal settings; suggested a shared file plus a user-override file. [S] https://chat.pantsbuild.org/t/16012990/vscode-users-will-it-be-problematic-for-the-pants-repo-to-ha . Tool-dirtying: issue that a build run leaves `.vscode/settings.json` dirty. [S] https://www.github.com/enola-dev/enola/issues/545
- Absolute vs relative paths: pixi docs, mise-vscode and a pixi+ruff blog all use `${workspaceFolder}/...` forms, not absolute paths. [S] https://pixi.prefix.dev/dev/integration/editor/vscode/ ; https://hverlin.github.io/mise-vscode/guides/python ([F]: shows `"${workspaceFolder}/.venv"`, says the extension sets `python.defaultInterpreterPath` automatically); https://dev.to/nl_p_/how-to-use-python-pixi-with-ruff-in-vscode-15bc . Search summary claimed the mise-vscode maintainer advises against committing `settings.json` and suggests symlinks; the fetched guide page does NOT say this [U].
- Works well / moved upstream: pixi started as manual interpreter selection (VS Code treated `.pixi` env as conda, tried to auto-activate, failed without conda; CMake tooling needed `code` launched from an activated terminal, "brittle"); resolved partly by native pixi support in the Python extension (v2024.10.0). [F] https://github.com/prefix-dev/pixi/discussions/415 . Direction: editor reads the manager natively rather than manager writing the file.
- Lost comments / diff churn from tools rewriting JSONC: no incident thread found.
- Supply-chain angle: a worm reportedly writes IDE config for persistence [U], see axis 1.

### 3. OS package handling

- Homebrew docs: project Brewfile as dependency record; `brew bundle check || brew bundle install`; `--no-upgrade --no-lock` to avoid churn; installs current versions so pinning is weak. [S] https://docs.brew.sh/Brew-Bundle-and-Brewfile ; https://github.com/Homebrew/homebrew-bundle . Weak pinning stated by one guide, [S] https://dev.to/benriemer/macos-developer-setup-essential-homebrew-commands-for-2026-2p01
- Nix as alternative: ekino reports per-project flakes fixed onboarding drift; CMT reports improved onboarding; costs: learning curve, sparse docs; one NixOS-forum user's replacement of Homebrew "failed attempt", kept Homebrew for some packages; hybrid (Nix for tools, brew for casks) recurs. [S] https://betterstack.com/community/guides/linux/homebrew-vs-nix/ ; https://cmtelematics.com/?p=30099 ; https://site-6hz.pages.dev/posts/nix-as-a-homebrew-replacement-a-failed-attempt ; https://transcom.github.io/mymove-docs/docs/getting-started/application-setup/project-setup-homebrew-vs-nix . 4 sources.
- Devcontainer Features: most assume Debian-family; Alpine/RHEL fail ("dpkg: not found"); package names differ per distro (`build-essential` / `build-base` / `gcc`); some Features amd64-only on Ubuntu; spec issue proposes per-distro/arch metadata. [S] https://github.com/devcontainers/spec/issues/58 ; https://github.com/devcontainers/features/issues/765 ; https://github.com/devcontainers/features/issues/576
- rosdep: pip rule broken on Ubuntu 24.04/Jazzy (PEP 668); rosdep wraps installs in sudo so env vars do not pass through; workaround system-wide `/etc/pip.conf`; apt GPG key expiry broke CI (NO_PUBKEY); `sudo rosdep init` then `rosdep update` required first. [S] https://discourse.openrobotics.org/t/rosdep-for-pip-is-broken-on-jazzy/38981 ; https://discourse.openrobotics.org/t/ros-gpg-key-expiration-incident/20669.md ; https://docs.ros.org/en/foxy/Tutorials/Intermediate/Rosdep.html
- Homebrew's own devcontainer script runs `sudo apt-get update` then installs via wrapper. [S] https://github.com/Homebrew/homebrew-bundle (devcontainer on-create script). Shows the sudo-in-setup-script pattern in the wild, not a complaint.
- bindep: no experiences found.
- Sudo prompts in CI: no dedicated thread found; only the rosdep sudo-wrapping item above.

### 4. Agent skills / rules distribution

- Patterns in use: symlinks from a central git repo (ai-rules-sync); per-tool generated outputs (rulesync, skillshare, ruler); shared `~/.claude/skills` loaded by Cursor and OpenCode; git submodules with symlinks; copy-paste. [S] https://lbb00.github.io/ai-rules-sync/guide/what-is-ais.html ; https://github.com/udecode/ruler ; https://flaviocopes.com/apps/tutorials/share-agent-skills-across-agents/ ; https://github.com/jonzarecki/skillmo . 10+ tool/blog sources; all are authors of competing tools, so complaint evidence is partly marketing.
- Drift complaints: "CLAUDE.md in one project says one thing, .cursor/rules in another says something else"; AGENTS.md "three months behind"; 10 repos x 3 configs = 30 files to sync (one calculation); one developer forgot one of 5 copies. [F] pederaa dev.to ; [S] https://dev.to/prathakmalik/your-claudemd-doesnt-scale-version-your-ai-standards-as-code-4ogf ; https://getunblocked.com/blog/keeping-claude-md-agents-md-cursorrules-in-sync/
- Symlinks do not cross repos; break on Windows for mixed teams; hard links break silently. [F] pederaa
- Unpinned fetch: `npx skills add` records ref in the URL, not a lock; branch-head fetch means upstream edits change agent behavior silently (framed as supply-chain risk). [S] https://github.com/luisalima/skills-lock (third-party project's pitch). Vercel lock hashes are tracked only for GitHub sources; non-GitHub git URLs lack hash tracking; v3 lock required, older locks wiped on read. [S] https://www.mintlify.com/vercel-labs/skills/advanced/lock-files . Commenter in #549 asks "why not using the sha commit hash in the lock file?" [F]
- Local edits overwritten: not explicitly complained about in the Vercel threads [F]; no dedicated thread found. Per-file hashes and `modified`/`missing` verify states proposed in #283 [F].
- Private vs vendored skills before gitignoring `.agents/skills`: open question in #549 [F].
- APM (Microsoft): `apm.yml` deps pinned by tag/branch/ref, `apm.lock` pins commit SHA, `apm install` fails on manifest/lock mismatch, Renovate and Dependabot managers exist; `#1.0.0` exact vs `#^1.0.0` range. [S] https://microsoft.github.io/apm/reference/manifest-schema/ ; https://docs.renovatebot.com/modules/manager/apm/ ; https://dev.classmethod.jp/en/articles/dependabot-apm-version-updates/ ; https://docs.jfrog.com/artifactory/docs/jf-agent-apm . No user complaint threads about APM found. Lockfile filename inconsistent across sources (`apm.lock` vs `apm.lock.yaml`) [U].
- Team-level request: Cursor forum asks for Teams bound to a git repo with auto-sync. [S] https://forum.cursor.com/t/team-rules-and-skills-from-a-git-repo-context-engineering-as-code/173422.md
- Copying cannot judge whether rules are still correct: "identical copies of a rotten rule set are still rotten." [F] pederaa

### 5. Trigger staleness (lock changed by `git pull` / branch switch)

- Direct incident threads were NOT found. Searches for `git pull` + lockfile change + stale `node_modules` / husky `post-checkout` returned only Git LFS hook man pages.
- Closest adjacent evidence:
  - direnv: `.envrc` plus watched files trigger reload at next prompt; for `use flake`, `flake.nix`/`flake.lock` are watched by nix-direnv, but direnv's own allow gate does not cover them [F] https://github.com/direnv/direnv/issues/1244 ; [S] https://github.com/nix-community/nix-direnv
  - nix-direnv: in some cases does not detect that an imported file changed and keeps serving cached values; older regression where touching `flake.nix` no longer refreshed on next prompt, needed leave/re-enter. [S] https://discourse.nixos.org/t/direnv-zsh-not-reacting-to-change-in-change-to-flake-nix/19908 (old; fix status unknown)
  - devenv recommends `direnv reload` when caches seem stale. [S] https://devenv.sh/blog/authors/sander/ ; https://github.com/cachix/devenv/issues/1137 (not read)
  - mise: per-prompt hook returns early "when nothing relevant changed", i.e. change detection is mtime/hash based on config files, so a pull that changes config is picked up at next prompt by design. [S] https://mise.jdx.dev/troubleshooting.html . No report of this failing.
  - Skills sync: one author uses git hooks (pull/checkout/rebase) specifically because skills go stale after pull. [S] wu_kun dev.to URL above. Vercel `skills` fresh-clone case: lock exists, skills absent, nothing restores them. [F] #549
- Git itself: whether `post-merge` runs on fast-forward pull and `post-checkout` on pull was not confirmed [U].

negative:
- No Hacker News, Reddit or Lobsters thread was reached; the search tool returned vendor blogs, docs, advisories and GitHub issues. Community sentiment (praise for hooks, "forgotten sync" complaints) is largely absent or secondhand.
- No direnv slowness complaint threads found.
- No incident of a tool losing JSONC comments or churning `.vscode/settings.json` diffs from a toolchain manager found; only generic commit-vs-ignore debate and one tool-dirties-file issue.
- No `bindep` experiences; no dedicated "sudo prompt in CI" thread.
- No APM user complaint threads; APM evidence is design docs and integration write-ups.
- No incident of derived artefacts going stale specifically after `git pull`/branch switch.
- Mise advisory details come from CVE mirrors/aggregators; versions and dates unconfirmed. The mise-vscode "maintainer advises against committing" claim contradicted by the fetched page (page silent).
- npm 12 default change rests on a single Semgrep post.
- Agent-skill distribution evidence is dominated by authors of competing tools (selection bias).

leads:
- GitHub issues of `jdx/mise`, `direnv/direnv`, `nix-community/nix-direnv`, `cachix/devenv` read directly (search by "stale", "pull", "reload", "trust"): needs working GitHub access.
- Hacker News Algolia queries: "mise trust", "direnv allow", "pnpm approve-builds", "npm 12 allowScripts" for real practitioner sentiment.
- Read mise issue #2164 and the v2026.10.19 changelog directly to confirm the cd-trust incidents and fix scope.
- Husky / lefthook / simple-git-hooks docs and issues on `post-merge`/`post-checkout` for lockfile-change triggers (the closest prior art for axis 5).
- uv `sync` / `UV_*` auto-sync behavior, `cargo` build-script (`build.rs`) and Bazel repository-rule execution complaints: automatic-execution lane not covered here.
- devcontainer `postCreateCommand` / `updateContentCommand` failure reports (silent staleness after rebuild).
- `renv`, `rustup` `rust-toolchain.toml` auto-install on `cd` (surprise download) as automatic-execution examples.
- Vercel `skills` PR #564 and the draft per-file-hash verify spec from #283 for pinning/verify design.
