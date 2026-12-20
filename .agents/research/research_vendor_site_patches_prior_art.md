# Research: site overlays in vendored and hermetic outputs, prior art

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822), discussion `.agents/discussions/vendor-site-patches.md`
**Expires:** 2027-06-20

## Direct Answer

Tools split three ways on what a lock pins about a local overlay: the inputs (Nix), the result (Spack, Cargo), or both (Bazel). Tools that claim hermetic output keep ambient configuration out and let declared configuration in. Guix, Go, pip, Debian, Kustomize and Helm were not verified.

| Tool | Do local overlays reach the output | Default | What the lock pins | Host-dependent facts |
|---|---|---|---|---|
| Nix flakes | Ambient overlays do not; `~/.config/nixpkgs` is ignored. Overlays declared in `flake.nix` do. | Ambient excluded, declared included | Inputs: `rev` and `narHash` per input | `currentSystem`, `currentTime`, `nixPath` disabled under pure evaluation |
| Spack | Yes, through layered scopes (defaults, system, site, user, environment) | Opt-out with `SPACK_DISABLE_LOCAL_CONFIG` | Result: concrete specs in `spack.lock` | A lock reproduces only "on the same or a compatible machine" |
| Bazel | Overrides in `MODULE.bazel` do. `bazel vendor` excludes repo rules marked `local` or `configure`. | Declared overrides in; host-reading rules out | Both: registry file hashes and extension digests as inputs, `generatedRepoSpecs` as results | Host-dependent extensions get one entry per OS or architecture |
| Conan 2 | Profiles are not in the lockfile; a deployer copies the current graph | Deployer is opt-in | Versions and revisions only; settings stay with the profile | Deployer path encodes arch and build context |
| Cargo | `cargo vendor` ignores `[source]` config unless `--respect-source-config` | Opt-in | `Cargo.lock` holds results; `[patch]` lives in the manifest | not covered |

## Key findings

- Nix separates ambient from declared state. A site overlay reaches the output only when it is written into the pinned tree. [nixpkgs config](https://nixos.org/manual/nixpkgs/stable/#chap-packageconfig), [pure-eval](https://nix.dev/manual/nix/latest/command-ref/conf-file.html), [flakes](https://nix.dev/manual/nix/latest/command-ref/new-cli/nix3-flake.html)
- Bazel pins inputs and results together. Inputs make drift detectable; results are replayed. [lockfile](https://bazel.build/external/lockfile)
- `bazel vendor` leaves out host-reading rules. [vendor](https://bazel.build/external/vendor)
- Spack's lock records the result, and re-concretizing from the manifest "may concretize differently in the presence of different explicit or default configuration settings". [environments](https://spack.readthedocs.io/en/latest/environments.html), [configuration](https://spack.readthedocs.io/en/latest/configuration.html)
- Conan keeps the profile outside the lock, so one lock gives different graphs under different profiles. [lockfiles](https://docs.conan.io/2/tutorial/versioning/lockfiles.html), [deployers](https://docs.conan.io/2/reference/extensions/deployers.html)
- `cargo vendor` ignores replacement config by default and prints the config to commit. [cargo vendor](https://doc.rust-lang.org/cargo/commands/cargo-vendor.html)

## negative

- No postmortem found on an unpinned site overlay breaking reproducibility. Spack's caveat is the nearest documented warning.
- The Nix manual does not say whether environment variables are blocked under pure evaluation.
- The Guix manual returned HTTP 403; nothing about Guix is sourced.
- Not checked: Bazel `single_version_override` patches, `--repo_env` in the lockfile, Spack microarchitecture detection.
- No publication dates were visible on the fetched pages.

## leads

- Guix transformations and manifests from a mirror or the manual's git source.
- Bazel remote execution and `--repo_env`.
- Helm and Kustomize, render-time versus deploy-time overlays.
