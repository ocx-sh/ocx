# Research: site overlays in hermetic builds, competitive tools and community reports

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822), discussion `.agents/discussions/vendor-site-patches.md`
**Expires:** 2027-06-20

## Direct Answer

Comparable tools pin the result of an overlay per platform (mise, rules_multitool) or record the inputs an extension read (Bazel). Community reports exist for both failure directions: a site overlay kept out of a hermetic build leaves tools without certificates, and a host-specific result written into a lock breaks the next platform. Several findings rest on search snippets and are marked.

## Competitive

| Tool | Overlay reaches output | Default | Lock pins | Host-dependent values |
|---|---|---|---|---|
| mise | Yes; system, global and `*.local` files merge | Opt-out (`locked_scopes`) | Result per platform; each config file gets its own lockfile | Per-platform entries, `--platform` selects |
| aqua | Registries and policy are overlay inputs; global config only with `-a` | Opt-in; default policy allows the standard registry only | Checksums (unverified); registry `ref` immutable | not found |
| Bazel core | Root-module overrides, flags and rc files | Opt-in per flag | Extension inputs including environment variables read, plus results | Host probing discouraged under remote execution |
| rules_multitool | not covered | n/a | Result: URL, sha256, os, cpu per binary | Platform chosen at build time |
| Go | `replace` and `vendor/` of the main module only | Vendor used when present | `go.mod`, `go.sum` | `GOFLAGS`, `GOPROXY` stay outside |
| Spack | Layered scopes plus `-C` | Site, user and system scopes apply by default | Concrete specs, not config | "same or compatible machine" |

- mise writes a lockfile beside every overlay file: `mise.local.toml` gets an uncommitted `mise.local.lock`, `mise.<env>.toml` gets a committed `mise.<env>.lock`. [lock](https://mise.jdx.dev/dev-tools/mise-lock.html), [config](https://mise.jdx.dev/configuration.html)
- aqua moved its policy from a per-user variable to a file in the repository root, because every team member had to set the variable. [policy](https://aquaproj.github.io/docs/reference/security/policy-as-code/git-policy)
- Bazel overrides take effect in the root module only, and patch files must live in the source tree. [module globals](https://bazel.build/rules/lib/globals/module)
- `MODULE.bazel.lock` records each extension's inputs, including the environment variables it used. [lockfile](https://bazel.build/external/lockfile)
- `--repo_env` reaches repository rules only; `--action_env` no longer reaches them by default. [flags](https://bazel.build/versions/9.0.0/reference/command-line-reference)
- Remote execution docs offer two ways to supply host-derived data: checked-in artifacts or `--override_repository`. [remote rules](https://bazel.build/remote/rules)
- Go applies `replace` only from the main module. [modules reference](https://go.dev/ref/mod)

## Community reports

Overlay kept out, and it hurt:

- 2023-09: `--tls_client_certificate` did not affect `http_archive`; trust has to go through `startup --host_jvm_args`. [bazel#19560](https://github.com/bazelbuild/bazel/discussions/19560)
- 2024-04, merged 2024-08: nixpkgs made `NIX_SSL_CERT_FILE` an impure variable so fetchers trust a proxy certificate. [nixpkgs#303307](https://github.com/NixOS/nixpkgs/pull/303307)
- 2025-02: a Nix build needed both `SSL_CERT_FILE` and `NIX_SSL_CERT_FILE`; certificate trust is per tool. [fzakaria](https://fzakaria.com/2025/02/28/nix-migraines-nix-ssl-cert-file)
- 2025-08: a company firewall fixed by setting `NIX_SSL_CERT_FILE`. [NixOS Discourse](https://discourse.nixos.org/t/mitm-ssl-issues-when-running-behind-company-firewall/67879/2)

Overlay or host result let in, and it hurt:

- 2023-07: `pip.parse` wrote a platform-specific result, so the lockfile differed between macOS and Linux. Bazel then stored one entry per OS or architecture. [bazel#19154](https://github.com/bazelbuild/bazel/issues/19154)
- 2024-02: the lockfile stored `rust_host_tools` for the x86_64 Linux host and other platforms reused it. [rules_rust#2452](https://github.com/bazelbuild/rules_rust/issues/2452)
- 2024-02: a Linux-made lockfile failed on macOS for the rules_go `go_sdk` extension; closed as not planned, and reproducible extensions may opt out of the lock. [bazel#21491](https://github.com/bazelbuild/bazel/issues/21491)
- 2024-10: a changed `PATH` busted the action key. [fzakaria](https://fzakaria.com/2024/10/23/bazel-knowledge-mind-your-path)
- mise v2026.10.19, from a search snippet: a lockfile committed on one machine no longer fails `mise install --locked` on another platform. [release notes](https://newreleases.io/project/github/jdx/mise/release/v2026.10.19)

## negative

- Guix could not be read (HTTP 403 on the manual, twice).
- No primary source on getting a corporate certificate bundle into a hermetic Bazel toolchain, and no report about remote execution workers.
- No Spack or Conan issue found where site or user config broke a lock.
- devbox, pkgx and asdf were not read. What `aqua-checksums.json` pins is unverified.
- Counter-evidence: in the 2019 bazel-discuss thread on `PATH`, a nix-shell user argued that host values in the action key improve reproducibility, and Bazel rolled back a strict default that broke local builds. [thread](https://groups.google.com/g/bazel-discuss/c/AZek-OR1t7A) (older than 18 months)
