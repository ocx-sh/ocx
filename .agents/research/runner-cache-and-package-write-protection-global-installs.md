# Research: Where version managers put user-installed global packages

## Metadata

**Date:** 2026-12-23
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/runner-cache-and-package-write-protection.md`
**Expires:** 2027-06-23

One researcher, web only. "(snippet)" marks a claim not read on the full page.

## Direct Answer

All four scopes exist. Shared across versions: Homebrew. Per exact version:
nvm, mise. Pinned per installed tool: Volta. Per language minor version in the
user's home: pip. NixOS has a read-only store, fails with `EACCES`, and advises
a prefix in the home directory. No fetched source scopes npm globals per Node
major version.

## Findings

- **nvm.** Per exact version, `~/.nvm/versions/node/vX.Y.Z/lib/node_modules`.
  `--reinstall-packages-from=<version>` reinstalls by name and version;
  `$NVM_DIR/default-packages` seeds every new install.
  <https://github.com/nvm-sh/nvm/blob/master/README.md>
- **Homebrew.** The formula writes `prefix = #{HOMEBREW_PREFIX}` into
  `libexec/lib/node_modules/npm/npmrc`; other modules are kept across
  upgrades. <https://github.com/Homebrew/homebrew-core/blob/HEAD/Formula/n/node.rb>
- **mise.** Per active version unless `.npmrc` sets `prefix`.
  `~/.default-npm-packages` seeds new versions and is deprecated in favour of
  `npm:` tool entries. <https://mise.jdx.dev/lang/node.html>
- **asdf-nodejs.** `$HOME/.default-npm-packages` installs after each Node
  install; the location of globals is not stated.
  <https://github.com/asdf-vm/asdf-nodejs>
- **Volta.** Each global package is pinned to the default Node at install time.
  <https://docs.volta.sh/advanced/packages>
- **NixOS.** `npm install -g` fails with `EACCES`; the wiki advises
  `npm set prefix ~/.npm-global`, project-local installs or `npx`.
  <https://wiki.nixos.org/wiki/Node.js>
- **Snap.** `SNAP_DATA` is per revision and copied to the new revision on
  refresh (snippet); `SNAP_COMMON` is shared.
  <https://snapcraft.io/docs/reference/administration/data-locations/>
- **pip user scheme.** `~/.local/lib/pythonX.Y/site-packages`, per minor
  version; scripts are shared. <https://peps.python.org/pep-0370/>
- **npm.** `prefix` defaults to the Node install location
  (<https://docs.npmjs.com/cli/v11/configuring-npm/folders>). `npm rebuild`
  lists recompiling C++ addons after installing a new Node
  (<https://docs.npmjs.com/cli/v11/commands/npm-rebuild>).

## negative

- The nixpkgs nodejs source was not checked; the asdf globals path was not
  verified; sources disagree on `SNAP_COMMON` during a revert.

## leads

- Volta's per-package pin; Snap's copy on refresh, which is per revision
  without starting empty; mise moving to per-tool entries.
