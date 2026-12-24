# Discussion: Runner package cache and package write protection

State: handed-off → architect · Updated: 2026-12-23
Ratified: 2026-12-23 → architect
Settled: 33 settled, 31 tentative, 2 open
Confidence: ratified by the owner in conversation after reviewing the design; the question budget was lifted at the owner's request. Research dated 2026-12-20 and 2026-12-23. Measurements ran on one Linux host with ocx 0.6.8 and 0.7.0-canary+20261222000357; nothing was run on Windows or macOS.

## Intent

The owner's words, condensed: caching OCX packages on CI runners got a first
step (a blob cache that can be filled and used) but no worked-out approach.
A remote cache is not required now. For file caches there is no routine to
fill them, no retention policy (possibly not needed for a first working
version), and no guide for setting caching up on persistent runners.
Separately: installed packages are not write protected, and some packages or
tools write files next to the tool, or the tool itself, mostly during
initialization. Is running a package hermetic, can writes be prevented, and
would a read-only package make such a tool crash?

## Non-goals

- [settled · human] A remote cache.
- [settled · agent] A command that finds modified packages, or a content hash
  over installed packages.
- [settled · agent] `.pyc` files shipped inside packages.
- [settled · agent] Protection against root. A container running as root needs a
  read-only mount.
- [settled · human] Changes in the mirror repositories. They follow once 0.7.0 is
  released and are tracked in the sessions named under Related.

## Requirements

- [settled · human] The first version covers persistent runners with a surviving
  disk and ephemeral runners that restore a cache archive per job.
- [settled · human] Several machines may share one cache directory. An entry
  removed while another job needs it costs a download, never an error.
- [settled · human] A tool cannot change an installed package, and has a place of
  its own to write to.

## Decisions

Cache:

- [settled · human] Three storage words. A **cache** is a directory where every
  entry can be downloaded again and is digest-checked on read, so OCX may delete
  any entry at any time. A **store** is kept while referenced and `ocx clean`
  removes the rest (`packages/`, `layers/`, home `blobs/`). A **snapshot** is a
  pinned copy, never evicted (`index/`).
- [settled · human] `[cache] dir`, `--cache-dir` and `OCX_CACHE_DIR` replace
  `[blobs] cache_dir`, `--blob-cache-dir` and `OCX_BLOB_CACHE_DIR`. The old names
  are in no release, so there is no alias. Blobs move one level down to
  `<dir>/blobs/<registry>/`, which leaves room for other kinds of entries.
- [settled · human] `[blobs] dirs`, `--blob-dir` and `OCX_BLOB_DIR` stay as they
  are: read-only sources that OCX never writes to or prunes. Lookup order: home,
  `[blobs] dirs` in list order, the cache, the registry. Setting the cache
  directory alone is enough to read from it and write to it.
- [settled · human] Retention is by age since last use and by total size:
  `max_age`, `max_size`, and `prune_interval` for how often it runs after a pull.
  The settings live in the `config.toml` of the machine and are never read from a
  project. `ocx cache prune [--dry-run] [--max-age …] [--max-size …]` runs it now.
- [settled · agent] Without `max_age` and `max_size`, nothing is ever removed.
- [settled · human] The settings have dedicated types, shared by config, flags
  and variables: `Duration`, `Size`, and `PruneInterval`, which is `"always"`,
  `"never"` or a `Duration`. `"0s"` means the same as `"always"`.
- [settled · human] White space never matters: `"20 GB"` and `"20GB"` are equal.
  Durations accept the well-known names GitLab accepts.
- [settled · agent] `update.interval` and `managed.interval` use the same
  `Duration`. Every value they accept today keeps its meaning.

Data directory:

- [settled · human] A package names its writable directory with
  `${self.dataPath}` in `metadata.json`. OCX derives it from the package name:
  `<data>/<registry>/<repository>/`, shared by all versions. A publisher narrows
  it by appending (`${self.dataPath}/24`). No scope per digest and no token for
  the home directory of the user.
- [settled · agent] `<data>` is `OCX_DATA_DIR`, else `$OCX_HOME/data`, else
  `~/.ocx/data`, resolved when the tool starts. OCX hands out the path and never
  creates the directory, so starting a tool writes nothing.
- [settled · agent] A vendored launcher uses `OCX_DATA_DIR` or nothing, and never
  guesses a home, because a Bazel action has none (raised by the owner). Without
  the variable, the token resolves to a path that cannot be created.
- [settled · agent] `ocx clean` keeps data directories. `ocx clean --data` removes
  those of packages that are no longer installed.
- [settled · agent] The directory is named after the name the package was
  requested by. One package reached under two names has two directories.
- [settled · human] First user: `crates/ocx_python/src/compose.rs` sets
  `PYTHONPYCACHEPREFIX=${self.dataPath}/pycache` with type `default` and private
  visibility, in place of `PYTHONDONTWRITEBYTECODE=1`. New app releases not
  starting on OCX 0.6.x is accepted.

Read-only packages:

- [settled · human] Installed files and directories lose their write permission
  (0444, 0555 for executables and directories), as in Nix. On Windows only files
  are protected. Accepted as a breaking change before 0.7.0.
- [settled · human] The opt-out belongs to the operator:
  `[packages] writable = ["ghcr.io/acme/flutter"]`. Such a package gets its own
  copy in place of hardlinks.
- [settled · agent] `ocx clean`, uninstall and garbage collection restore the
  write permission before they delete.
- [settled · agent] Applies to new installs. Packages already installed stay as
  they are.
- [settled · human] Documentation ships with the change: a guide for caching on CI
  runners, a troubleshooting page for users who hit the permission error, and a
  publishing page for package authors.

Rejected, so nobody proposes them again:

- Reflinks as the protection: not supported everywhere.
- Read-only files with writable directories: `pip install` and `npm install -g`
  still change the package (measured).
- Data inside the vendored tree: documented to work read-only, and its files are
  inputs of a Bazel build.
- `NPM_CONFIG_PREFIX` as a `constant` in package metadata: overrides the npm
  settings of the user (measured).

Settled by the owner at the start of the decision record, 2026-12-23:

- [settled · agent] `max_age` and `max_size` refuse zero, because it can be read
  as "no limit" (ccache) or as "empty the cache".
- [settled · human] `Duration` accepts decimals (`2.5 hrs`, `1.5 days`), as
  GitLab does, when the result is a whole number of seconds.
- [settled · human] `GB` and `G` are 1000-based, `GiB` and `Gi` 1024-based.
- [settled · human] A month is 30 days and a year 365.25 days, as in GitLab.
- [settled · human] The documentation has one linkable page that explains how
  value types such as durations and sizes are read. Every setting, flag and
  variable of such a type links to it.
- [settled · human] "Last use" is the modification time of a cache entry,
  refreshed on a hit at most once a day. No extra index file.

Open for the decision record:

- [open · human] [NEEDS CLARIFICATION: what is the path that cannot be created on
  Windows? `/dev/null/ocx-data` was tested on Linux only.]
  Recommended: decide with a Windows test — no evidence yet.
- [open · agent] [NEEDS CLARIFICATION: which jobs may prune one shared directory
  at the same time?]
  Recommended: one, chosen by a non-blocking lock, and the others skip — a second
  walk of the same directory gains nothing.

## Files and interfaces touched

- Config and flags: `crates/ocx_config/src/blobs.rs`,
  `crates/ocx_config/src/config.rs`, `crates/ocx_config/src/refresh.rs`
  (`parse_interval`), `crates/ocx_config/src/update.rs`,
  `crates/ocx_env/src/vars.rs`, `crates/ocx_cli/src/app/context_options.rs`.
- Cache: `crates/ocx_oci/src/blob_lookup.rs`,
  `crates/ocx_oci/src/blob_lookup/writer.rs`, a new `ocx cache` group beside
  `crates/ocx_cli/src/command/clean.rs`.
- Token: `crates/ocx_launch/src/template.rs`, `crates/ocx_launch/src/launch.rs`,
  `crates/ocx_shim/src/direct.rs`,
  `crates/ocx_package/src/metadata/env/resolver.rs`,
  `crates/ocx_package/src/metadata/template.rs`,
  `crates/ocx_package_manager/src/composer.rs`, `crates/ocx_python/src/compose.rs`.
- Write protection and removal: `crates/ocx_store/src/hardlink.rs`,
  `crates/ocx_store/src/codesign.rs` (signs files, so it must run before they are
  protected), `crates/ocx_package_manager/src/tasks/clean.rs`,
  `crates/ocx_package_manager/src/tasks/garbage_collection.rs`.
- Consumers of the old cache name outside this repository: one `rules_ocx` test
  (`e2e/rbe/tests/test_offline.py`) and `ocx-sdk-python`.
- Decision records it builds on: `.claude/artifacts/adr_package_export_import.md`,
  `.claude/artifacts/adr_interpolation_token_grammar.md`,
  `.claude/artifacts/adr_interface_freeze.md`.

## Assumptions

- [tentative · recon] The blob cache is built: `--blob-cache-dir`,
  `OCX_BLOB_CACHE_DIR`, config `[blobs] cache_dir`. Concurrent writers of one
  digest are safe without a lock. Nothing prunes it.
- [tentative · recon] `ocx pull` with a cache directory set already fills the
  cache; no dedicated warm-up command exists or is documented.
- [tentative · recon] Package `content/` files are hardlinks into a shared
  layer store with owner-write kept, so an in-place write by a tool changes
  the layer and every package that links it. Nothing re-checks the extracted
  tree. `crates/ocx_store/src/hardlink.rs:4` states the safety premise that
  content is never written after creation; nothing enforces it.
- [tentative · recon] Package metadata has no field for a writable location,
  state directory or init step.
- [tentative · recon] Permission bits do not bind a process running as root:
  `capabilities(7)` says `CAP_DAC_OVERRIDE` bypasses write permission checks.
  Nix adds a read-only bind mount for that reason. No surveyed tool closes the
  gap with mode bits.
- [tentative · recon] OSTree has the same layout as OCX (hardlinked checkouts
  from a content-addressed store) and names in-place edits as corruption of
  the store and every other checkout. pnpm, also hardlink-based, re-checks a
  modified store file before linking (`verifyStoreIntegrity`, default on).
- [tentative · recon] A read-only `$OCX_HOME` is partly prepared and never
  tested end to end: ledger, consent stamp, launcher directory, index and
  toolchain render degrade to a warning; lock and temp paths on `ocx exec`
  are untraced; no acceptance test mounts the home read-only.
- [tentative · recon] `ocx clean` and garbage collection call
  `remove_dir_all` with no permission change first
  (`crates/ocx_package_manager/src/tasks/clean.rs:583`,
  `crates/ocx_package_manager/src/tasks/garbage_collection.rs:182`).
  Read-only directories inside installed content would make them fail;
  read-only files alone would not.
- [tentative · recon] Measured 2026-12-23 with ocx 0.6.8: one in-place write
  to an installed binary changes the layer; `ocx pull` does not repair it, and
  deleting the package directory and pulling again brings the damaged file
  back.
- [tentative · recon] Measured with 0.7.0-canary+20261222000357, home mounted
  read-only, container root, no network: `ocx exec` and `ocx env` exit 0 (one
  consent warning on `exec`); `ocx package exec` exits 74 unless the same call
  ran once on the writable home; `ocx pull` exits 0 with a render warning when
  the project is writable. A write into the binary is refused. The home must
  be mounted at the path it was filled under, because `refs/` links are
  absolute.
- [tentative · recon] Measured, same build: with files read-only, tools run,
  a user write is refused, a new file beside the tool is allowed, `ocx clean`
  and `rm -rf` work; container root still writes. With directories read-only
  too, `ocx clean` exits 77 and `rm -rf` fails.
- [tentative · recon] Measured: `cp -r` and `shutil.copytree` out of a
  read-only package give 0444 copies the user cannot edit. This is the main
  user-visible cost of read-only files.
- [tentative · recon] Measured on the owner's home (98 packages, 135,367
  files): 2 packages had new files, both Python, `.pyc` only; no file had been
  modified in place after install. One host, not a survey.
- [tentative · recon] `setup-ocx` already caches
  `$OCX_HOME/{blobs,layers,packages,tags}` by default, keyed on a hash of
  `ocx.lock`, so ephemeral GitHub runners are covered. A fresh 0.7.0 home has
  no `tags/`; it has `index/`, which the action does not cache.
- [tentative · recon] Measured 2026-12-23, package directory copied and modes
  set by hand. `pip install` and `npm install -g` write into the package today
  and with read-only files. With read-only directories `pip` exits 0 and
  installs for the user instead, `npm` exits 243 with `EACCES`.
- [tentative · recon] Measured, Python 3.14.10, start plus ten standard
  imports: 79 ms today; 465 ms with read-only directories (no `.pyc` can be
  written); 80 ms with `PYTHONPYCACHEPREFIX` in a writable directory; 104 ms
  with `.pyc` files shipped in the package (`compileall`, unchecked-hash),
  first start 118 ms instead of 469 ms, package 250 MB to 271 MB unpacked.
- [tentative · recon] Measured, 0.7.0 canary, Python and gh: empty home from
  the network 5.8 s; empty home, offline, from a read-only cache given as
  `--blob-dir` 3.6 s; home already filled 38 ms. An unwritable cache directory
  is a warning, exit 0.
- [tentative · agent] Reinstalling per job and write protection solve the same
  problem from two sides: a fresh home per job gets clean copies and its
  writes die with the job; a home that persists passes writes on to the next
  job and needs protection.
- [tentative · recon] On the owner's host four node versions are installed and
  `npm root -g` names a different `packages/…/content/lib/node_modules` for
  each. The node package's metadata sets only `PATH`, and the token grammar has
  no user directory, so a package cannot redirect npm today without
  `${self.dataPath}`. No open issue covers this. A directory shared across
  versions keeps the installs; native addons may still need a rebuild after a
  node major update (not measured).
- [tentative · recon] Measured, npm of node 24.24.0: `NPM_CONFIG_PREFIX` beats
  the user's `~/.npmrc`; a `prefix` in the npmrc inside the package loses to
  both `~/.npmrc` and the user's variable, and expands `${HOME}` and other
  variables. With the package fully read-only and `prefix=${HOME}/.npm-global`
  shipped, `npm install -g` exits 0, but the installed command is not on
  `PATH`.
- [tentative · recon] Measured: a `constant` in package metadata replaces a
  value the caller had set. The `default` type sets a variable only when it is
  unset, and is absent in v0.6.8.
- [tentative · recon] Measured: `ocx package exec` refuses a package whose
  metadata holds `${self.dataPath}` with exit 65, on 0.6.8 and on the 0.7.0
  canary, even when the command does not use the variable.
- [tentative · recon] The mirror can add a file to a package through a command
  build (`build.command`, `docs/reference/mirror-yml.md` in
  `ocx-sh/ocx-mirror`); not tried for node.
- [tentative · recon] Measured, npm of node 24.24.0: `NPM_CONFIG_GLOBALCONFIG`
  pointing at a file with `prefix=${HOME}/.npm-global` loses to the user's
  `~/.npmrc` and to the user's `NPM_CONFIG_PREFIX`; `npm install -g` exits 0
  with the package read-only. `corepack enable` exits 1 with `EACCES` when
  directories are read-only. The Windows zips of 20.0.0 and 24.18.1 ship no
  npmrc. Not tested through OCX, on Windows or on macOS.
- [tentative · recon] Reported by the `ocx-contrib-00` session on 2026-12-23,
  measured there on Linux with node 24.18.1, a local registry and the real
  `pipeline patch`: the dependency route works and the user's own npm settings
  still win. The dependency must be pinned by digest. After the patch an
  installed command is no longer on `PATH`, which works today, so patching
  before 0.7.0 breaks that flow on current OCX. With `HOME` unset npm writes to
  a literal `./${HOME}/.npm-global`. `npm config set -g` fails on a read-only
  package. `corepack enable --install-directory ~/.npm-global/bin` works. No
  published version is patched yet.
- [tentative · recon] Measured, Python 3.14.10: `PYTHONPYCACHEPREFIX` also
  moves the `.pyc` files of the user's own scripts into the data directory and
  is inherited by virtual environments; `python -I` and `python -E` ignore it.
  Files are stored under the full source path, so package versions do not
  clash in a shared directory, and old versions leave files behind.
- [tentative · recon] `crates/ocx_python/src/compose.rs:192-196` gives every
  Python app package `PYTHONPATH`, `PATH` and `PYTHONDONTWRITEBYTECODE=1`, to
  keep `__pycache__` out of the package. The published `pypa/pipx` carries the
  Python variables with private visibility, so they do not reach the user's
  shell.
- [tentative · recon] Measured, `http --version` (httpie, Python 3.14.10,
  package and interpreter read-only), first start / later starts: today 901 /
  856 ms; prefix in a data directory 933 / 191 ms, 6.4 MB written; prefix set
  but `PYTHONDONTWRITEBYTECODE=1` kept 956 / 853 ms; `.pyc` files shipped in
  app and interpreter 218 / 186 ms, app 19.8 MB to 38.1 MB unpacked. So a
  prefix set only by the interpreter package does not help app packages.
- [tentative · recon] Measured in a Bazel genrule on this host: `HOME` and
  `OCX_HOME` are unset, `TMPDIR` is `/tmp`. `processwrapper-sandbox` allowed a
  write to `~/.ocx`; `linux-sandbox` is not available here. Documented, not
  measured: `linux-sandbox` makes the file system read-only
  (https://bazel.build/docs/sandboxing), and in a Bazel test `HOME` is
  recommended to be `$TEST_TMPDIR`
  (https://bazel.build/reference/test-encyclopedia).
- [tentative · recon] Measured, Python 3.14.10: `PYTHONPYCACHEPREFIX` below
  `/dev/null` gives exit 0, no message and no `.pyc` beside the source; without
  the variable Python writes `.pyc` beside the source. A vendored `gh`
  launcher starts with an empty environment. Windows not tested.
- [tentative · recon] Reported by the `ocx-mirror-4a` session on 2026-12-23,
  from reading its code: the `ocx-mirror` side is commit 7b9d6a7d on
  `feat/python-pycache-prefix`, not pushed. Published X.Y.Z app versions stay
  as they are. Versions that are not X.Y.Z (such as `2.0.0.dev0`) are pushed
  again on every run, so they would move to the new metadata. With 0.7.0
  `OCX_CONTAINER_CLI_TAG` and both `ocx` pins must follow, and
  `hex/interface-freeze-0.7` should land first.

## Verification

- Several pulls into one empty cache at the same time all succeed. A job killed
  while writing leaves nothing a later reader accepts. A prune during a read
  costs a download, not an error. With limits set, the cache stays within them.
- Every spelling in
  `.agents/research/runner-cache-and-package-write-protection-duration-size-spelling.md`
  is a test case, for config, flag and variable. Interval values that work today
  keep their meaning.
- `pip install` and `npm install -g` cannot change a package. `ocx clean` and
  uninstall succeed on Linux, macOS and Windows.
- A Python app starts fast the second time (measured by hand: 856 ms to 191 ms for
  httpie), and leaves nothing behind in a Bazel action.
- A value the user has set wins over a `default` from the package.

## Research

- `.agents/research/runner-cache-and-package-write-protection-codebase-recon.md`
  — codebase recon, 2026-12-20.
- `.agents/research/runner-cache-and-package-write-protection-prior-art.md`
  — prior-art web scan, 2026-12-20.
- `.agents/research/runner-cache-and-package-write-protection-writable-data.md`
  — who decides about write access and how a package gets a writable
  directory, 2026-12-20 (snippet-level sources).
- `.agents/research/runner-cache-and-package-write-protection-store-modes.md`
  — mode bits, mounts, link modes and content checks in Nix, OSTree, Git, Go,
  Bazel, pnpm, uv, pixi, overlayfs, from primary sources, 2026-12-20.
- `.agents/research/runner-cache-and-package-write-protection-read-only-home.md`
  — what `ocx` writes to its home when only running installed packages, and
  what its removal code does with read-only content, 2026-12-20 (incomplete:
  locks and temp untraced).
- `.agents/research/runner-cache-and-package-write-protection-global-installs.md`
  — where nvm, Homebrew, mise, Volta, NixOS and pip put user-installed
  packages, 2026-12-23.
- `.agents/research/runner-cache-and-package-write-protection-duration-size-spelling.md`
  — what GitLab, `jiff` and `bytesize` accept, and the tested table of spellings,
  2026-12-23.

## Related

- Issue ocx-sh/ocx#760, "Share one blob cache directory between concurrent
  runners, with an eviction policy" (open). This design covers its acceptance
  criteria, except network file systems and different user IDs, which it leaves open.
- `.claude/artifacts/research_blob_retention_policy.md`
- `.claude/artifacts/research_concurrent_blob_cache_writes.md`
- `.agents/discussions/bazel-hermetic-package-bundles.md`
- Follow-ups outside this repository, all waiting for 0.7.0:
  https://github.com/ocx-contrib/mirror-astral-sh/pull/17 (Python interpreter),
  branch `feat/python-pycache-prefix` in ocx-sh/ocx-mirror (not pushed), the npm
  prefix patch in ocx-contrib/mirror-nodejs.
