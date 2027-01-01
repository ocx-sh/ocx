// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Every environment variable OCX reads, declared once.

crate::env_vars! {
    // ── Core configuration ──

    /// Absolute path to the running `ocx`, set on every spawn so a child OCX starts from that binary, not whatever `$PATH` resolves.
    ///
    /// Set it by hand only to pin a specific `ocx`; the pin must be an absolute path. Unset, or
    /// empty (empty counts as unset on every platform), a launcher falls back to the `ocx` its
    /// record names (toolchain launchers only), else the first `ocx` on `PATH`. That walk takes
    /// absolute entries only and skips the launcher's own directory and any other launcher.
    /// OCX sets the installed `ocx` path when the running binary is that one and the path is
    /// safely owned, else the running binary; never empty.
    pub OCX_BINARY_PIN: Path, Public, on_invalid = Default, propagation = BinaryPin;
    /// The OCX data root — `$OCX_HOME`, else `~/.ocx`.
    ///
    /// Forwarded set-always as the resolved root, or an `ocx exec --clean` child (no `HOME`)
    /// resolves another root and misses the package the parent just materialized. The files
    /// `ocx self setup` writes may export it.
    ///
    /// The project walk skips an `ocx.toml` sitting exactly here. That file is the global
    /// toolchain manifest, reached only through `--global`, never by upward discovery.
    pub OCX_HOME: Path, Public, on_invalid = Default, propagation = SetupWritten;
    /// Boolean — disables network access when truthy. Mirrors `--offline`.
    /// A signature or SBOM is still read from the registry when no local copy passes the check.
    ///
    /// Tag-to-digest resolution must come from the local index or a digest pin; an unpinned tag
    /// missing locally errors immediately. `--offline` takes precedence.
    ///
    /// With `OCX_REMOTE` it is pinned-only mode. `ocx package verify` and `ocx package sbom` read
    /// local copies first, then the registry, and never the Sigstore trust services. A keyless signature check needs a
    /// pinned Rekor key from a trust-root rung or the cache. Without one it exits 81 and never skips verification.
    pub OCX_OFFLINE: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Boolean — a tag-only reference missing from the local index errors instead of
    /// being fetched; digest-pinned content still fetches. Mirrors `--frozen`.
    ///
    /// A tag in the local index resolves from cache; a digest or `ocx.lock` pin still fetches. An
    /// unpinned tag missing from it exits 81, as does a frozen `ocx index update`.
    ///
    /// Unlike `OCX_OFFLINE` it still downloads; patch companions and the managed-config tier
    /// are unaffected. The flag takes precedence; combining with `OCX_REMOTE` is a usage error
    /// (exit 64), with `OCX_OFFLINE` offline wins.
    pub OCX_FROZEN: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Boolean — uses the remote index by default when truthy. Mirrors `--remote`.
    ///
    /// Routes tag list, catalog and tag resolution to the registry. Pure-query commands (
    /// `ocx index list`, `ocx index catalog`, `ocx package description pull`) persist nothing; run
    /// `ocx index update` to refresh the snapshot.
    ///
    /// Digest-addressed reads still consult the local index first. `--remote` takes precedence.
    pub OCX_REMOTE: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Paths to explicit configuration files, separated like `PATH` (`:` on Unix, `;` on Windows).
    /// Mirrors `--config`, which takes one path.
    ///
    /// Each file layers on the discovered chain and the managed tier in list order, a later file
    /// winning on conflicting scalars; `--config` loads after the whole list. At most 32 files.
    ///
    /// A missing file is an error naming it; an empty value is unset and empty entries are skipped.
    /// A path containing the separator cannot be listed. With `OCX_NO_CONFIG` the listed files
    /// still load.
    pub OCX_CONFIG: PathList, Public, on_invalid = Default, propagation = UserInput;
    /// Boolean — skip the discovered config-tier chain; every file `--config` and `OCX_CONFIG` name
    /// still loads and a system-tier lock survives. Forwarded to child OCX.
    ///
    /// Also drops the `[managed]` snapshot and the `OCX_MANAGED_CONFIG` read. A system-tier policy
    /// in `/etc/ocx/config.toml` still loads, filtered to its locked sections (`[records]` and
    /// `[telemetry]` among them), and an unreadable system file still aborts (exit 78).
    ///
    /// Env-only: there is no `--no-config` flag. Hermetic pattern:
    /// `OCX_NO_CONFIG=1 ocx --config /ci/ocx.toml ...`.
    pub OCX_NO_CONFIG: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Path to an explicit project `ocx.toml`. Mirrors `--project`.
    ///
    /// A file loads directly and a directory resolves to `<dir>/ocx.toml`. Precedence: `--project`,
    /// this variable, the CWD walk; `OCX_NO_PROJECT` prunes the last two. Empty is unset.
    ///
    /// A path that does not exist exits 79, a directory with no `ocx.toml` exits 64, an unreadable
    /// one exits 74. A relative value joins onto the working directory with no component
    /// collapsed, so child processes read the same file from any directory. On Windows, a
    /// drive-relative value such as `C:ocx.toml` resolves against that drive's current directory.
    /// Explicit paths follow symlinks; the CWD walk rejects a symlinked `ocx.toml`.
    pub OCX_PROJECT: Path, Public, on_invalid = Default, propagation = UserInput;
    /// The OCX version that runs a command: a tag, a `sha256:` digest, both joined with `@`, or `none` for the installed OCX.
    ///
    /// Mirrors `--use-version`, which wins over it; it wins over `use-version` in `ocx.toml`. Empty is unset.
    /// OCX passes the choice on to every program that it starts, with the digest of a tag it looked up.
    /// `ocx self` and `--global` always run the installed OCX and do not read it.
    pub OCX_USE_VERSION: String, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Boolean — skip the CWD walk and `OCX_PROJECT`; explicit `--project` paths still load.
    ///
    /// Skips the CWD walk and ignores `OCX_PROJECT`; explicit `--project` still loads. Env-only: no
    /// `--no-project` flag.
    ///
    /// Forwarded so children also skip discovery. Hermetic pattern:
    /// `OCX_NO_PROJECT=1 ocx --project /ci/ocx.toml exec -- ...`.
    pub OCX_NO_PROJECT: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Path at which the CWD walk for a project `ocx.toml` stops; relative values join onto the
    /// working directory. An explicit `--project` or `OCX_PROJECT` is not bounded by it.
    ///
    /// The walk probes the ceiling directory and never ascends above it, so a project file there is
    /// found and one in a parent is not. It already stops at the first `.git` entry; this bounds it
    /// where no repository marks the edge, such as a CI workspace under a shared parent.
    pub OCX_CEILING_PATH: Path, Public, on_invalid = Default, propagation = UserInput;
    /// Boolean — commands that stamp shell-activation consent as a side effect write none;
    /// `--consent` / `--no-consent` outrank it and `ocx shell allow` ignores it.
    ///
    /// Forwarded, else a script run by `ocx exec` that calls `ocx pull` stamps after all.
    ///
    /// Covers `add`, `remove`, `lock`, `update`, `upgrade`, `pull`, `exec` and `init`.
    /// `ocx exec --no-consent` sets it on the child too; `--consent` does not clear it.
    ///
    /// Set it in a pipeline or image, not an interactive profile: exported globally, growing a lock
    /// past the stamped sources leaves the project inert.
    pub OCX_NO_CONSENT: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Path to the local index directory. Mirrors `--index`.
    ///
    /// Swaps the whole local index collection (default `$OCX_HOME/index/`) for a shipped one, never
    /// a partial overlay. It is meant for a bundled copy in a GitHub Action, Bazel rule or
    /// devcontainer. `--index` takes precedence.
    ///
    /// Under `--remote` or `OCX_REMOTE`, tag- and catalog-addressed lookups bypass it, while
    /// digest-addressed lookups still consult it first.
    pub OCX_INDEX: Path, Public, on_invalid = Default, propagation = UserInput;
    /// Directories searched, read-only, for the blobs a command needs before it contacts a registry.
    /// Mirrors `--blob-dir`, which is repeatable.
    ///
    /// A list in the platform path-list syntax: `:` on Unix, `;` on Windows. Empty entries are
    /// skipped, an empty value is unset, and a list of more than 32 entries is refused (exit 78). A directory that is missing
    /// here is skipped with one warning on first use. Every blob is checked against its digest, so a
    /// directory cannot change what a digest means.
    ///
    /// A `--blob-dir` flag replaces the whole list, and the list replaces `[blobs] dirs`. Forwarded,
    /// so a launcher re-entry reads the same directories.
    pub OCX_BLOB_DIR: PathList, Public, on_invalid = Default, propagation = UserInput;
    /// Directory where blobs fetched from a registry are kept for later runs. Mirrors
    /// `--cache-dir`.
    ///
    /// Writable, unlike `OCX_BLOB_DIR`; OCX never writes into a blob directory. An empty value is
    /// unset. `--cache-dir` takes precedence, and this variable outranks `[cache] dir`.
    /// Forwarded, so a launcher re-entry fills the same cache.
    pub OCX_CACHE_DIR: Path, Public, on_invalid = Default, propagation = UserInput;
    /// The registry a bare identifier resolves under; outranks `[registry] default`, else
    /// `ocx.sh`. Empty is unset.
    ///
    /// Forwarded so every frame of a launch chain agrees.
    ///
    /// Environment-only: no CLI flag, so the forwarded value is the one this invocation read. An
    /// empty value clears an inherited setting rather than travelling onward.
    pub OCX_DEFAULT_REGISTRY: String, Public, on_invalid = Default, propagation = UserInput;
    /// Comma-separated `host[:port]` authorities that may be dialled over plain HTTP.
    ///
    /// Forwarded, or a child with a narrower set cannot reach a registry the parent just pulled from.
    ///
    /// Union with `[registries.<name>] insecure`; only a system-tier `insecure = false` subtracts.
    /// Names match exactly as `host[:port]`.
    ///
    /// Also gates plain `http://` `[mirrors]` targets. Credentials travel in the clear; an HTTPS
    /// registry naming an `http` token realm, or redirected to `http://`, is still refused.
    pub OCX_INSECURE_REGISTRIES: HostList, Public, on_invalid = Default, propagation = UserInput;
    /// Boolean — allow a tag resolving to a yanked index entry. Forwarded to child OCX.
    ///
    /// Without it a tag resolve against a yanked entry of the public index exits 65. This holds
    /// online and against a local copy with no network. `ocx index update` does not bypass it. A
    /// digest-pinned reference never needs it, and a project resolved from `ocx.lock` is
    /// unaffected by a yank.
    pub OCX_ALLOW_YANKED: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;

    // ── Resolution and launch state ──

    /// Path to the patch snapshot file `ocx patch freeze` writes, whose pinned digests win over live tag lookups.
    /// Forwarded to child OCX.
    ///
    /// While set, every command but `ocx patch sync` (refused, exit 78) and `ocx patch freeze` uses
    /// only the snapshot's pinned digests and records no pin. An omitted companion is absent; a
    /// required one fails with exit 79, as does a missing pinned blob under `--offline`.
    ///
    /// Format versions 2 and 3 are read; any other exits 65. Version 3 lists rule sets and applies only
    /// where each is admitted. Independent of `--frozen`; `ocx clean` roots the snapshot's companions
    /// and rule sets only while this is set.
    pub OCX_PATCH_SNAPSHOT: Path, Public, on_invalid = Default, propagation = UserInput;
    /// JSON object mapping an upstream host to a mirror string or `{"registry"?, "index"?}`,
    /// the same union `[mirrors."<host>"]` accepts. Forwarded to child OCX.
    ///
    /// A string value redirects both the `registry` and `index` roles; the object form splits them.
    /// A role value is `scheme://host[/repo-key-prefix]`.
    ///
    /// Replaces the `[mirrors]` entry per host and per role; unlike a config-file `registry` entry
    /// it cannot drop a namespace off the compiled-in index. A malformed value (bad JSON, wrong
    /// shape, `http://` for a host not plaintext-eligible) fails the command that reads the mirror table.
    pub OCX_MIRRORS: Json, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// JSON object encoding the resolved `[patches]` config; forwarded only when configured.
    pub OCX_PATCHES: Json, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Boolean — `ocx self setup` modifies no shell profile. Mirrors `--no-modify-path`.
    ///
    /// Suppresses both PATH surfaces on every platform, the managed profile blocks and the
    /// session-level registration; each location still shows in the summary as `skipped_opt_out`.
    /// Second rung of the ladder: `--no-modify-path`, this variable, `[shell] modify_path`, then
    /// allowed.
    ///
    /// The opt-out persists as `modify_path = false`; there is no positive flag. Only truthy values
    /// enable it.
    pub OCX_NO_MODIFY_PATH: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// OCI reference overriding `[managed].source` for this invocation only; empty is unset,
    /// `OCX_NO_CONFIG` suppresses it. Forwarded to child OCX.
    ///
    /// Never written back to the seed; only `ocx config setup` and
    /// `ocx self setup --managed-config` write it. Resolving the tier never fetches: pair the variable with an
    /// explicit `ocx config update` in CI.
    ///
    /// Forwarded to children. Suppressed entirely by `OCX_NO_CONFIG`.
    pub OCX_MANAGED_CONFIG: String, Public, on_invalid = Default, propagation = UserInput;
    /// Boolean — kill switch for the managed-config background refresh; `ocx config update` still works.
    ///
    /// Forwarded, or a child's refresh replaces the managed tier with config the parent never saw.
    ///
    /// Silences both the `apply` and `notify` postures of the background tick. `ocx config update`
    /// still runs; `ocx self setup` and `ocx config setup` still re-sync an adopted seed regardless
    /// (use `--offline` to skip that).
    ///
    /// The tick is also off when `CI` is truthy, `OCX_OFFLINE` is set or stderr is not a terminal.
    /// Distinct from `OCX_NO_UPDATE_CHECK`, which covers the OCX self-update notice.
    pub OCX_NO_CONFIG_REFRESH: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Directory execution records are written to; absent or empty turns recording off.
    /// Forwarded so every frame of a launch chain records into the outermost sink.
    ///
    /// Equivalent to `--records-dir` on `ocx exec` and `ocx package exec` and to the
    /// `[records] dir` key. Unset at every tier means no record and no added I/O.
    ///
    /// Forwarded, so a launcher re-entry (`ocx launcher exec`, which takes no flags) writes to the
    /// same sink. The flag overrides it; a system-tier `[records]` declaration locks the section
    /// and this variable then has no effect.
    pub OCX_RECORDS_DIR: Path, Public, on_invalid = Default, propagation = UserInput;
    /// Filename template for each execution record; forwarded alongside `OCX_RECORDS_DIR`.
    ///
    /// No `OCX_RECORDS_REQUIRED` exists: fail-closed recording is config-file-only operator policy.
    ///
    /// Equivalent to `--records-name` and the `[records] name` key; the flag overrides it. The
    /// placeholders are `{time}`, `{pid}`, `{rand}` and `{host}`; an unrecognized one is a
    /// configuration error (exit 78), never a literal.
    ///
    /// Needs a sink from `OCX_RECORDS_DIR`, `--records-dir` or `[records] dir`. Locked with the
    /// rest of `[records]` under a system-tier policy.
    pub OCX_RECORDS_NAME: String, Public, on_invalid = Default, propagation = UserInput;

    // ── Telemetry ──

    /// Switch for exporting usage telemetry; unset or empty defers to `[telemetry]` in config.
    ///
    /// `1`, `y`, `yes`, `on` and `true` turn it on; `0`, `n`, `no`, `off` and `false` are an explicit off.
    /// Every spelling is ASCII case-insensitive and never trimmed. `log` prints the payload as one JSON
    /// line on stderr and sends nothing: no connection opens and no installation id is written.
    /// Every opt-out, `--offline` and a locked `enabled = false` turns a `log` run off too.
    ///
    /// Any other value, a non-UTF-8 one included, exits 78 naming this variable and never the value,
    /// before any command runs. A typo never arms export and never defers to a file that could.
    /// Forwarded to child OCX, so a nested run agrees with its parent.
    pub OCX_TELEMETRY: Choice["1", "y", "yes", "on", "true", "0", "n", "no", "off", "false", "log"], Public, on_invalid = ErrorInCommand, propagation = UserInput;

    // ── Toolchain ──

    /// Lazy materialization mode (`never` / `always`), the weakest tier of the `lazy-mode` ladder.
    ///
    /// Not forwarded: it changes when content materializes, never which digest resolves.
    ///
    /// `never` (default) composes eagerly, `always` composes a shim that defers the download to
    /// first invocation. Case-insensitive, unlike the `--lazy-mode` flag and the `ocx.toml` key.
    ///
    /// An unrecognized value exits 78 naming this variable. Overridden by the `--lazy-mode` flag,
    /// `[package."<id>"]`, `[group.<name>]` and the top-level `lazy-mode` key.
    pub OCX_LAZY_MODE: Choice["never", "always"], Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Lazy materialization report (`silent` / `progress`); not forwarded, like `OCX_LAZY_MODE`.
    ///
    /// `silent` (default) or `progress`, case-insensitive. `progress` opens a channel on the
    /// controlling terminal only when the first-invocation download actually happens. It falls
    /// back to `silent` where no terminal is reachable (Docker build, CI, `setsid`).
    ///
    /// Read inside `ocx launcher shim`, never by the composing command. Overridden by
    /// `--lazy-report`, `[package."<id>"]` and the top-level key; there is no group tier.
    pub OCX_LAZY_REPORT: Choice["silent", "progress"], Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Toolchain activation mode (`env` / `bin` / `none`), the weakest tier of the `activate`
    /// ladder. Not forwarded, like `OCX_LAZY_MODE`.
    ///
    /// `env` composes the toolchain environment every prompt (default), `bin` puts the home's
    /// `active/bin` on `PATH` only, `none` withdraws what OCX owns. Case-insensitive, not trimmed.
    ///
    /// An unrecognized value exits 78 naming this variable; the `ocx.toml` key is a
    /// parse error (exit 78). Sits below the `ocx.toml` `activate` key.
    pub OCX_TOOLCHAIN_ACTIVATE: Choice["env", "bin", "none"], Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Boolean — composed paths pin to digest roots; the weakest tier of the `pinned` ladder.
    ///
    /// Unset and an explicit `false` are different answers. Below `--pinned` / `--no-pinned` and
    /// the `ocx.toml` `pinned` key.
    ///
    /// True names the digest roots `ocx.lock` pins, so a later `ocx update` does not reach that
    /// environment; false follows the rendered `links/<group>/<entry>` links, the default.
    ///
    /// A root entry whose link is absent or stale composes on its digest path; dependency paths
    /// always do. An unparseable value exits 78 naming this variable.
    pub OCX_TOOLCHAIN_PINNED: TriBool, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Root under which project toolchain homes render — the env tier of `toolchain_dir`.
    ///
    /// Weakest tier: `config.toml` wins. A refused root exits 78.
    pub OCX_TOOLCHAIN_DIR: Path, Public, on_invalid = Default, propagation = UserInput;
    /// Boolean — skip the policy-gated auto-verify and the signed index catalog check; `--verify` and `--no-verify` win. Forwarded to child OCX.
    ///
    /// Skips the policy-gated auto-verify on `install`, `pull` and every command that auto-installs
    /// on demand (`exec`, `env`, `package exec`, `package env`, patch discovery), and the signature
    /// check of the index catalog of every index source a command reads. `install`, `pull`,
    /// `index update`, `index sync`, `index catalog` and `index list` carry the `--verify` /
    /// `--no-verify` flag. The flag outranks this variable for the one run, the index catalog check
    /// included. A skipped package that publishers or a policy cover prints one `warning:` line per invocation.
    ///
    /// With no publishers listed in the index and no `[[trust.policy]]` covering a package, verification does not run regardless.
    pub OCX_NO_VERIFY: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Boolean — `ocx vendor` and `ocx package vendor` apply site patches to the vendored packages. Mirrors `--vendor-patches`.
    ///
    /// Read by those two commands only; every other command ignores it, and an invalid value still
    /// exits 78 everywhere. `--vendor-patches` and `--no-vendor-patches` outrank it for the one run,
    /// and `--manifest-only` ignores it. Unset means off.
    pub OCX_VENDOR_PATCHES: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;

    // ── Shell activation ──

    /// Project directories (separated like `PATH`) the per-prompt shell hook may activate in
    /// without a consent stamp, subtrees included.
    ///
    /// An entry is an exact canonicalized directory, or with a trailing `/*` that directory and
    /// everything beneath it.
    pub OCX_CONSENT_PATHS: PathList, Public, on_invalid = Default, propagation = UserInput;
    /// Comma-separated OCI namespaces; a project whose whole lock names sources inside them
    /// activates without a directory grant or a consent stamp.
    ///
    /// Each token is `<registry>/<first-path-segment>`, with or without a trailing `/*`; there is
    /// no whole-registry token, and one malformed token discards the whole variable with a warning.
    /// Additive with `[shell.consent] namespaces`.
    ///
    /// The match is against the sources the lock names, however each package reached this
    /// machine. It never covers a project's own `[env]` table.
    pub OCX_CONSENT_NAMESPACES: String, Public, on_invalid = Default, propagation = UserInput;
    /// Boolean — `ocx self activate` skips the shell-completion block.
    ///
    /// `PATH` prepend and the global env eval still run. Use it when a framework such as oh-my-zsh
    /// or a Nix completion store manages completions.
    ///
    /// `ocx shell completion` without `--if-enabled` generates the script regardless; with it, this
    /// variable is the first rung of the policy that decides whether anything prints.
    pub OCX_NO_COMPLETION: Bool, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Boolean — disables the per-prompt shell hook; `ocx self activate` still runs at shell start.
    ///
    /// `ocx self activate` still prepends `PATH`, loads completions and evals the global env, but
    /// registers no per-prompt hook. Read once at shell start, so exporting it mid-session takes
    /// effect at the next shell.
    ///
    /// The only variable that makes a shell wholly inert: `OCX_NO_CONFIG` leaves explicit
    /// `--config` files and the consent grants active. Boolean, not tri-state; `--hook` is the
    /// positive channel.
    pub OCX_NO_HOOK: Bool, Public, on_invalid = ErrorInCommand, propagation = UserInput;

    // ── Output, logging and runtime ──

    /// Log level, as `--log-level` accepts it; the flag wins. Defaults to `info`.
    ///
    /// Not read, so never refused, when `--log-level` is given.
    pub OCX_LOG_LEVEL: String, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Log level for console messages only; outranks `OCX_LOG_LEVEL` there.
    ///
    /// Not read, so never refused, when `--log-level` is given.
    pub OCX_LOG_CONSOLE: String, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Boolean — suppresses the stdout report and the transfer progress bars.
    pub OCX_QUIET: Bool, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Maximum number of root packages pulled in parallel.
    ///
    /// Applies to every command that fans out through the package manager (`install`, `pull`,
    /// `package pull`, `exec`, `env`). `0` uses all logical cores, unlike Cargo's `--jobs 0` which
    /// errors.
    ///
    /// Negative or non-numeric values exit 78 naming this variable; unset is unbounded. `--jobs`
    /// takes precedence.
    pub OCX_JOBS: Integer, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Boolean — kill switch for the background self-update and toolchain drift checks; forwarded to child OCX.
    ///
    /// The checks are also off when `CI` is truthy, `OCX_OFFLINE` is set, stderr is not a terminal,
    /// or the command is `version`, `about` or `shell completion`. The drift notice additionally
    /// skips `update`, `lock`, `add`, `remove` and `init`. This variable also suppresses the
    /// throttle state write.
    ///
    /// Distinct from `OCX_NO_CONFIG_REFRESH`, which silences only the managed-config tick.
    pub OCX_NO_UPDATE_CHECK: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// Throttle interval of the background update checks, such as `12h`, `7 days` or `1d 12h`.
    ///
    /// Beats `[update] interval`. Not forwarded: a personal preference, like `OCX_LAZY_MODE`.
    ///
    /// Unset means `1d`; `0` checks on every eligible invocation; a number alone is seconds.
    /// Surrounding whitespace is trimmed. An invalid value exits 78.
    ///
    /// The check waits for a registry round trip and never fails the command. It is also suppressed
    /// when stderr is not a terminal or `CI` is set, whatever the interval; `ocx self update`
    /// always bypasses it.
    pub OCX_UPDATE_CHECK_INTERVAL: String, Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// `RefreshPolicy` wire value for OCX's own update check; beats `[update] self`. Not forwarded.
    ///
    /// `notify` (default) prints a notice naming `ocx self update`, `apply` installs the newer OCX
    /// after the command finishes without changing its exit code, `manual` never checks. Lowercase
    /// only; an unrecognized value exits 78 naming this variable.
    ///
    /// Beats the config file. `apply` needs a terminal on stderr, `CI` unset, online, and
    /// `OCX_NO_UPDATE_CHECK` unset, and does nothing for an OCX that `ocx self setup` did not
    /// install.
    pub OCX_SELF_UPDATE: Choice["apply", "notify", "manual"], Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// `RefreshPolicy` wire value for the toolchain drift check; beats `[update] toolchain`. Not forwarded.
    ///
    /// `notify` (default) prints one stderr line per toolchain file with drift, naming
    /// `ocx update`; `apply` is read as `notify`, since only `ocx update` moves a pin; `manual` never
    /// checks. Lowercase only; other values exit 78 naming this variable.
    ///
    /// The check compares the lock's platform digests with the registry without writing the local
    /// index. It probes a project only when it is consented. It stays silent on a missing or
    /// stale lock, a registry error or a 5-second timeout.
    pub OCX_TOOLCHAIN_UPDATE: Choice["apply", "notify", "manual"], Public, on_invalid = ErrorInCommand, propagation = UserInput;
    /// Boolean — skip ad-hoc code signing of macOS binaries after installation.
    pub OCX_NO_CODESIGN: Bool, Public, on_invalid = ErrorAlways, propagation = UserInput;

    // ── Credentials and certificates ──

    /// Extra CA roots — a path or inline PEM (contains `-----BEGIN`); empty is unset.
    ///
    /// Adds trust for registry, index, forge and Sigstore clients on top of the host store and
    /// compiled-in roots. Wins over every `config.toml` tier unless the `extra_ca_certs` pair is
    /// system-locked, when it is ignored with a warning.
    ///
    /// A failure still reports `UnknownIssuer` (exit 69). On Windows an inline PEM can hit
    /// cmd.exe's 8,191-character limit; use a path.
    pub OCX_EXTRA_CA_CERTS: PathOrPem, Public, on_invalid = Default, propagation = UserInput;
    /// Sigstore trusted root for `ocx package verify` and `ocx package sbom`, the only commands that read it.
    ///
    /// The environment form of `--sigstore-trusted-root`; the flag wins. A path (bare or `file://`) to a
    /// trusted-root JSON document, or a directory holding `trusted_root.json`. It replaces the root of the one
    /// instance the run selected: the instance `--sigstore` names, else the public instance. The root must carry
    /// the Fulcio CAs, the CT log keys and the pinned Rekor key together; CA anchors alone are refused with
    /// exit 78. It bypasses TUF, so keeping it current is the operator's job.
    ///
    /// Install-time verification and the index catalog check take each instance's root from its
    /// `[sigstore."<host>"]` table, the convention file, the cache, then TUF.
    pub OCX_SIGSTORE_TRUSTED_ROOT: Path, Public, on_invalid = Default, propagation = UserInput;
    /// OIDC bearer token for keyless signing, below `--identity-token-file`/`-stdin`.
    ///
    /// Used by `ocx package sign` and `ocx package attest` only when neither
    /// `--identity-token-file` nor `--identity-token-stdin` is given; ambient CI detection and
    /// browser OAuth rank below it. Child processes inherit it; OCX never logs it or writes it into
    /// its execution state, and `--clean` withholds it.
    ///
    /// A short-lived JWT (typically under 10 minutes): fetch a fresh one just before signing.
    pub OCX_IDENTITY_TOKEN: String, Public, secret, on_invalid = Default, propagation = Credential;
    /// Password for an encrypted signing key; never a flag, since `argv` is visible host-wide.
    ///
    /// Pair it with `--key <path>` or `OCX_SIGNING_KEY`; it opens a key and never names one. An
    /// unset variable reads as the empty password. That is the shape of a pair made by pressing
    /// enter twice in `cosign generate-key-pair`, so that case is supported rather than an error.
    ///
    /// Child processes inherit it; OCX never writes it into its execution state, and `--clean`
    /// withholds it. OCX does not generate key pairs.
    pub OCX_KEY_PASSWORD: String, Public, secret, on_invalid = Default, propagation = Credential;
    /// The signing key PEM itself, never a path, for `--key env://OCX_SIGNING_KEY`.
    ///
    /// A cosign `ENCRYPTED SIGSTORE PRIVATE KEY` envelope when signing, an SPKI public key for a
    /// `[[trust.policy]]` signer. For runners with no writable disk. Read literally as an `env://`
    /// target; a file key is `--key file://<path>`. Unset or empty exits 74 naming the variable;
    /// over 64 KiB exits 65. Child processes inherit it; OCX never writes it into its execution
    /// state, and `--clean` withholds it.
    pub OCX_SIGNING_KEY: String, Public, secret, on_invalid = Default, propagation = Credential;
    /// Headers sent with every telemetry export, `name=value[,name=value...]`; values are
    /// percent-decoded and names trimmed.
    ///
    /// Merges over `[telemetry] headers` per name, case-insensitively, except that a name a
    /// system-locked section sets wins. Sent only to the destination a `[telemetry].endpoint` in a
    /// config file names, never to one the `OTEL_EXPORTER_OTLP_*` variables name. A malformed value
    /// disables the export for the run with one warning that names this variable and never the value.
    /// Child processes inherit it; OCX never writes it into its execution state or prints it, and
    /// `--clean` withholds it, so a nested run under `--clean` exports without it. A token in a
    /// `[telemetry] headers` config file still reaches that run.
    pub OCX_TELEMETRY_HEADERS: String, Public, secret, on_invalid = Default, propagation = Credential;
    /// The API half of the forge credential pair (a forge access token).
    ///
    /// Read by `ocx package announce` and `ocx package claim` to open or update a pull or merge
    /// request; `--output` needs none. GitHub needs `repo` scope, GitLab `api`.
    ///
    /// Under `--transport git` it authenticates only the REST calls and `OCX_ANNOUNCE_GIT_TOKEN`
    /// carries the push. In a GitLab job an unset token falls through to `CI_JOB_TOKEN`, which cannot
    /// write through the API.
    pub OCX_ANNOUNCE_TOKEN: String, Public, secret, on_invalid = Default, propagation = SecretInput;
    /// The push-only forge credential (the secret half of `git push`'s Basic pair).
    ///
    /// Used only under `--transport git`, for every `git` call to the index remote; REST reads keep
    /// using `OCX_ANNOUNCE_TOKEN`. Unset or empty reuses the resolved API credential.
    ///
    /// Sent as the Basic password via git's config environment, never in a URL, `argv` or
    /// `.git/config`; the user half is `OCX_ANNOUNCE_GIT_USERNAME`. Child processes inherit it; OCX
    /// never writes it into its execution state, and `--clean` withholds it.
    pub OCX_ANNOUNCE_GIT_TOKEN: String, Public, secret, on_invalid = Default, propagation = Credential;
    /// The user half of the git write transport's Basic pair, default `gitlab-ci-token`;
    /// a value containing `:`, and an empty one, fall back to the default.
    ///
    /// Child processes inherit it; `--clean` withholds it.
    pub OCX_ANNOUNCE_GIT_USERNAME: String, Public, reference, on_invalid = Default, propagation = UserInput;
    /// Authentication type for one registry.
    ///
    /// `<REGISTRY>` is the registry name with every non-alphanumeric character replaced by `_`, case
    /// kept, so `docker.io` reads `OCX_AUTH_docker_io_TYPE`.
    ///
    /// `anonymous` sends no credentials and never asks a Docker credential helper. `basic` needs `USER` and
    /// `TOKEN`; `token` or `bearer` needs `TOKEN`; a missing one fails the command.
    ///
    /// Without `TYPE`, `USER` and `TOKEN` together mean `basic`, `TOKEN` alone `bearer`, a `USER` alone fails
    /// the command, and neither asks the Docker credential helper. An empty value counts as unset.
    pub OCX_AUTH_TYPE = "OCX_AUTH_{REGISTRY}_TYPE": Choice["anonymous", "basic", "token", "bearer"], Public, on_invalid = ErrorAlways, propagation = UserInput;
    /// User name for one registry; `<REGISTRY>` is the registry slug.
    ///
    /// Read for the `basic` type, which `TYPE` may leave to be inferred; ignored for any other type.
    pub OCX_AUTH_USER = "OCX_AUTH_{REGISTRY}_USER": String, Public, reference, on_invalid = Default, propagation = UserInput;
    /// Registry token for one registry; `<REGISTRY>` is the registry slug.
    ///
    /// The bearer token, or the password for `basic`; ignored unless the type is `bearer` or `basic`.
    pub OCX_AUTH_TOKEN = "OCX_AUTH_{REGISTRY}_TOKEN": String, Public, secret, on_invalid = Default, propagation = SecretInput;

    // ── Plumbing ──

    /// The execution state: what OCX last applied to the shell, and the policy a parent OCX passed down.
    ///
    /// The transport state: it tells a value OCX wrote from one you typed, and a child OCX reads it to see what
    /// the shell applied. Crossing into the interactive shell makes it a user-facing contract despite the
    /// private name. `unset __OCX_ENV_STATE` (`unset-env` in elvish) means forget: the next prompt starts over
    /// and leaves the applied values in place.
    ///
    /// A reader refuses any applied record on a credential key or an `OCX_AUTH_*` key, because reverting a
    /// forged record would drop your credential. Reserved: a package cannot declare it and `--env` cannot set it.
    pub __OCX_ENV_STATE: String, Plumbing, on_invalid = Default, propagation = State;
    /// Elvish only: the recording shell's pid and `$pwd`, so the hook re-runs on a directory change.
    ///
    /// Holds the pid, `$pwd`, the direnv/mise yield sentinels and the two consent-grant variables,
    /// space-joined; never set it by hand.
    pub __OCX_ENV_PWD: String, Plumbing, on_invalid = Default, propagation = HookLocal;
    /// A hook-local copy of a stood-down `__OCX_ENV_STATE`, never transported.
    ///
    /// Kept by a shell hook that cannot hold an unexported variable across prompts (elvish); removed at
    /// every projected spawn, so it never reaches a child. Never set it by hand.
    pub __OCX_ENV_STOOD_DOWN: String, Plumbing, on_invalid = Default, propagation = HookLocal;
    /// How many launchers have started one another in this process chain; a launcher refuses past the limit.
    ///
    /// Written by a launcher into the child it starts and passed on unchanged by every other spawn, so a
    /// launcher that starts itself (a trampoline resolving to its own directory) ends in an error, not a
    /// fork loop. Never set it by hand.
    pub __OCX_LAUNCHER_DEPTH: Integer, Plumbing, on_invalid = Default, propagation = UserInput;
    /// Tells an OCX that another OCX started exactly its file, so it does not choose a version again.
    ///
    /// Written by the OCX that hands over, read once at startup and removed before anything else runs.
    /// Never set it by hand.
    pub __OCX_HANDOVER: String, Plumbing, on_invalid = Default, propagation = HookLocal;
    /// Path of the installed OCX, the one your shell started, for a later OCX in the process chain.
    ///
    /// Counts only when it is an absolute path to an existing file and the reading OCX runs from the
    /// package store under `$OCX_HOME`. Never set it by hand.
    pub __OCX_INSTALLED: Path, Plumbing, on_invalid = Default, propagation = UserInput;

    // ── Test seams ──

    /// Fault stage injected into a project mutation.
    pub __OCX_TESTING_FAULT: String, Testing, on_invalid = Default, propagation = UserInput;
    /// File whose appearance releases a held `__OCX_TESTING_FAULT` stage.
    pub __OCX_TESTING_FAULT_RELEASE_FILE: Path, Testing, on_invalid = Default, propagation = UserInput;
    /// Fixed clock for the announce pipeline.
    pub __OCX_TESTING_ANNOUNCE_CLOCK: String, Testing, on_invalid = Default, propagation = UserInput;
    /// `hang`: the request for the cache lock never returns. `unsupported`: the file system has no locks.
    pub __OCX_TESTING_CACHE_LOCK: String, Testing, on_invalid = Default, propagation = UserInput;
    /// A path: the cache prune appends a line to `<path>.reached` after the listing and after the first removal,
    /// and each time waits for `<path>.go-listed` or `<path>.go-removed`.
    pub __OCX_TESTING_CACHE_PRUNE_PAUSE: Path, Testing, on_invalid = Default, propagation = UserInput;
    /// Seconds added to the clock of this machine as the cache reads it.
    pub __OCX_TESTING_CACHE_CLOCK_OFFSET: Integer, Testing, on_invalid = Default, propagation = UserInput;
    /// Milliseconds a config edit holds its lock.
    pub __OCX_TESTING_CONFIG_EDIT_HOLD_MS: Integer, Testing, on_invalid = Default, propagation = UserInput;
    /// Base URL replacing the forge API host.
    pub __OCX_TESTING_FORGE_BASE_URL: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Base URL replacing the GitHub REST API host for the packages deleter.
    pub __OCX_TESTING_GITHUB_API_URL: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Milliseconds the forge waits to confirm a write.
    pub __OCX_TESTING_FORGE_CONFIRM_MS: Integer, Testing, on_invalid = Default, propagation = UserInput;
    /// Milliseconds before a credential helper times out.
    pub __OCX_TESTING_HELPER_TIMEOUT_MS: Integer, Testing, on_invalid = Default, propagation = UserInput;
    /// Index transport timeouts, in milliseconds.
    pub __OCX_TESTING_INDEX_TIMEOUTS_MS: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Milliseconds of latency injected into registry calls.
    pub __OCX_TESTING_LATENCY_INJECT_MS: Integer, Testing, on_invalid = Default, propagation = UserInput;
    /// libc family the host detection reports.
    pub __OCX_TESTING_LIBC: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Boolean — the user has no home directory, which no variable can arrange on every system.
    pub __OCX_TESTING_NO_HOME: Bool, Testing, on_invalid = Default, propagation = UserInput;
    /// Makes the execution-record sink's probes fail.
    pub __OCX_TESTING_RECORDS_FAIL_PROBES: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Fault injected into the toolchain render.
    pub __OCX_TESTING_RENDER_FAULT: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Shells the live-shell tests must find (`1` / `all`, or a comma-separated list).
    pub __OCX_TESTING_REQUIRE_LIVE_SHELLS: String, Testing, on_invalid = Default, propagation = UserInput;
    /// OCI reference `ocx self` treats as its own image.
    pub __OCX_TESTING_SELF_IMAGE: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Marks the child re-run of the seam's no-global-subscriber test, which needs a process no sibling test has touched.
    pub __OCX_TESTING_SEAM_CHILD: String, Testing, on_invalid = Default, propagation = UserInput;
    /// File that gets one line for each start of `ocx`, so a test can count the starts.
    pub __OCX_TESTING_START_LOG: Path, Testing, on_invalid = Default, propagation = UserInput;
    /// Path replacing the system-tier config file.
    pub __OCX_TESTING_SYSTEM_CONFIG: Path, Testing, on_invalid = Default, propagation = UserInput;
    /// Marks the child re-run of a telemetry unit test that must see the proxy variables its parent set.
    pub __OCX_TESTING_TELEMETRY_PROXY_CHILD: String, Testing, on_invalid = Default, propagation = UserInput;
    /// Milliseconds before the toolchain lock times out.
    pub __OCX_TESTING_TOOLCHAIN_LOCK_TIMEOUT_MS: Integer, Testing, on_invalid = Default, propagation = UserInput;

    // ── Foreign: CI and terminal ──

    /// Set by most CI providers. When truthy, the background update check and the managed-config
    /// refresh are skipped; see `OCX_NO_UPDATE_CHECK` and `OCX_NO_CONFIG_REFRESH`.
    pub CI: Bool, Foreign, on_invalid = Default, propagation = UserInput;
    /// Disables colour output when set to any non-empty value.
    pub NO_COLOR: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// `0` disables colour output.
    pub CLICOLOR: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Non-`0` forces colour output.
    pub CLICOLOR_FORCE: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// The terminal type.
    ///
    /// `TERM=dumb` turns colour off. `NO_COLOR` and `CLICOLOR_FORCE` rank above it.
    pub TERM: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Log filter of the tracing subscriber.
    ///
    /// Fallback filter, read only when neither `OCX_LOG_CONSOLE` nor `OCX_LOG_LEVEL` is set and
    /// `--log-level` is not given. A filter that does not parse exits 78 naming `RUST_LOG`.
    pub RUST_LOG: String, Foreign, on_invalid = ErrorInCommand, reader = Dependency("tracing-subscriber"), propagation = UserInput;

    // ── Foreign: GitHub Actions ──

    /// `true` inside GitHub Actions.
    pub GITHUB_ACTIONS: Bool, Foreign, on_invalid = Default, propagation = UserInput;
    /// File GitHub Actions reads exported variables from.
    pub GITHUB_ENV: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// File GitHub Actions reads `PATH` additions from.
    pub GITHUB_PATH: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Commit the workflow runs on.
    pub GITHUB_SHA: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// GitHub server URL.
    pub GITHUB_SERVER_URL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// `owner/repo` of the workflow.
    pub GITHUB_REPOSITORY: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Workflow run id.
    pub GITHUB_RUN_ID: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Login of the user that triggered the workflow.
    pub GITHUB_ACTOR: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Numeric id of the user that triggered the workflow.
    pub GITHUB_ACTOR_ID: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// URL the runner serves OIDC tokens from.
    pub ACTIONS_ID_TOKEN_REQUEST_URL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Bearer token for `ACTIONS_ID_TOKEN_REQUEST_URL`.
    // Inherited: a tool under `ocx exec` signing keylessly needs it.
    pub ACTIONS_ID_TOKEN_REQUEST_TOKEN: String, Foreign, secret, on_invalid = Default, propagation = SecretInput;

    // ── Foreign: GitLab CI and other providers ──

    /// `true` inside GitLab CI.
    pub GITLAB_CI: Bool, Foreign, on_invalid = Default, propagation = UserInput;
    /// GitLab CI job token.
    pub CI_JOB_TOKEN: String, Foreign, secret, on_invalid = Default, propagation = SecretInput;
    /// URL of the GitLab CI job.
    pub CI_JOB_URL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// `group/project` path of the GitLab project.
    pub CI_PROJECT_PATH: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// URL of the GitLab project.
    pub CI_PROJECT_URL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Commit the GitLab pipeline runs on.
    pub CI_COMMIT_SHA: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Creation time of the GitLab pipeline.
    pub CI_PIPELINE_CREATED_AT: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Login of the GitLab user that started the job.
    pub GITLAB_USER_LOGIN: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Numeric id of the GitLab user that started the job.
    pub GITLAB_USER_ID: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OIDC token for keyless signing, from any provider.
    pub SIGSTORE_ID_TOKEN: String, Foreign, secret, on_invalid = Default, propagation = SecretInput;
    /// CircleCI OIDC token.
    pub CIRCLE_OIDC_TOKEN_V2: String, Foreign, secret, on_invalid = Default, propagation = SecretInput;

    // ── Foreign: telemetry ──

    /// Console-do-not-track convention; turns telemetry export off for any value that is not a false spelling.
    ///
    /// The value is trimmed first. Unset or empty means no opinion, and so do `0`, `n`, `no`, `off` and
    /// `false`. Every other value opts out, a non-boolean one included.
    ///
    /// A non-boolean value adds one warning that names this variable and never the value, and only on a
    /// run that asked for export.
    // TriBool, not Bool: the generic invalid-boolean notice would print on every run, and the telemetry
    // gate owns the one warning.
    pub DO_NOT_TRACK: TriBool, Foreign, on_invalid = Default, propagation = UserInput;
    /// OpenTelemetry SDK kill switch; a truthy value is honoured as an opt-out and turns
    /// telemetry export off.
    ///
    /// A value that is not a boolean is ignored and adds one warning that names this variable, only on
    /// a run that exports.
    // TriBool for the same reason as `DO_NOT_TRACK`: the gate owns the one warning.
    pub OTEL_SDK_DISABLED: TriBool, Foreign, on_invalid = Default, propagation = UserInput;
    /// OpenTelemetry logs exporter selector; honoured only as an opt-out, where `none` turns
    /// telemetry export off. Every other value is not honoured.
    pub OTEL_LOGS_EXPORTER: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OpenTelemetry service name; honoured as the exported `service.name`, below `[telemetry] service_name`.
    pub OTEL_SERVICE_NAME: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OpenTelemetry resource attributes, percent-decoded `key=value` pairs; honoured, below
    /// `[telemetry] resource_attributes`. A malformed pair is skipped.
    pub OTEL_RESOURCE_ATTRIBUTES: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OTLP endpoint for every signal; honoured as the export destination when `OTEL_EXPORTER_OTLP_LOGS_ENDPOINT`
    /// is unset.
    pub OTEL_EXPORTER_OTLP_ENDPOINT: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OTLP endpoint for logs; honoured as the export destination, used verbatim.
    pub OTEL_EXPORTER_OTLP_LOGS_ENDPOINT: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OTLP export timeout for every signal, in milliseconds; honoured when
    /// `OTEL_EXPORTER_OTLP_LOGS_TIMEOUT` is unset.
    pub OTEL_EXPORTER_OTLP_TIMEOUT: Integer, Foreign, on_invalid = Default, propagation = UserInput;
    /// OTLP export timeout for logs, in milliseconds; honoured.
    pub OTEL_EXPORTER_OTLP_LOGS_TIMEOUT: Integer, Foreign, on_invalid = Default, propagation = UserInput;
    /// OTLP transport protocol for every signal; honoured when `OTEL_EXPORTER_OTLP_LOGS_PROTOCOL`
    /// is unset, default `http/protobuf`. Any other value turns export off for the run with one
    /// warning naming the variable.
    pub OTEL_EXPORTER_OTLP_PROTOCOL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OTLP transport protocol for logs; honoured, default `http/protobuf`. Any other value turns
    /// export off for the run with one warning naming the variable.
    pub OTEL_EXPORTER_OTLP_LOGS_PROTOCOL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// OTLP headers for every signal; honoured only when `OTEL_EXPORTER_OTLP_ENDPOINT` names the
    /// destination and `OTEL_EXPORTER_OTLP_LOGS_HEADERS` is unset. Never sent to a `[telemetry]` endpoint.
    // Inherited: a tool under `ocx exec` exporting its own telemetry needs it.
    pub OTEL_EXPORTER_OTLP_HEADERS: String, Foreign, secret, on_invalid = Default, propagation = SecretInput;
    /// OTLP headers for logs; honoured when an `OTEL_EXPORTER_OTLP_*` endpoint names the destination.
    /// Never sent to a `[telemetry]` endpoint.
    // Inherited: a tool under `ocx exec` exporting its own telemetry needs it.
    pub OTEL_EXPORTER_OTLP_LOGS_HEADERS: String, Foreign, secret, on_invalid = Default, propagation = SecretInput;
    /// OTLP compression for every signal; not honoured, the request is never compressed.
    pub OTEL_EXPORTER_OTLP_COMPRESSION: String, Foreign, reader = Dependency("opentelemetry-otlp"), on_invalid = Default, propagation = UserInput;
    /// OTLP compression for logs; not honoured, the request is never compressed.
    pub OTEL_EXPORTER_OTLP_LOGS_COMPRESSION: String, Foreign, reader = Dependency("opentelemetry-otlp"), on_invalid = Default, propagation = UserInput;
    /// The job_id of the GitHub Actions job, its key in the workflow and not its display name; read as a
    /// telemetry attribute.
    pub GITHUB_JOB: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Attempt number of the GitHub Actions run, counted from 1; read as a telemetry attribute.
    pub GITHUB_RUN_ATTEMPT: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Number of times GitLab retried the job, counted from 0; read as a telemetry attribute.
    pub CI_JOB_RETRY_COUNT: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// `true` inside Buildkite; read as a telemetry attribute.
    pub BUILDKITE: Bool, Foreign, on_invalid = Default, propagation = UserInput;
    /// `true` inside CircleCI; read as a telemetry attribute.
    pub CIRCLECI: Bool, Foreign, on_invalid = Default, propagation = UserInput;
    /// `True` inside Azure Pipelines; read as a telemetry attribute.
    pub TF_BUILD: Bool, Foreign, on_invalid = Default, propagation = UserInput;
    /// URL of the Jenkins controller; with `BUILD_ID` it marks a Jenkins build, read as a telemetry attribute.
    pub JENKINS_URL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Id of the Jenkins build; with `JENKINS_URL` it marks a Jenkins build, read as a telemetry attribute.
    pub BUILD_ID: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Id of the GitLab pipeline; read as a telemetry attribute.
    pub CI_PIPELINE_ID: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Id of the GitLab job; read as a telemetry attribute.
    pub CI_JOB_ID: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Name of the GitLab job; read as a telemetry attribute.
    pub CI_JOB_NAME: String, Foreign, on_invalid = Default, propagation = UserInput;

    // ── Foreign: home, user and system ──

    /// The user's home directory.
    pub HOME: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// The user's home directory on Windows.
    pub USERPROFILE: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Drive of the Windows home directory.
    /// Passed only to the git process `ocx package announce` runs; never used to derive paths.
    pub HOMEDRIVE: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Path of the Windows home directory below `HOMEDRIVE`.
    /// Passed only to the git process `ocx package announce` runs; never used to derive paths.
    pub HOMEPATH: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows system root, upper-case spelling.
    pub SYSTEMROOT: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows system root.
    pub SYSTEM_ROOT = "SystemRoot": Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows program files directory.
    pub PROGRAM_FILES = "ProgramFiles": Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows 32-bit program files directory.
    pub PROGRAM_FILES_X86 = "ProgramFiles(x86)": Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows program data directory.
    pub PROGRAM_DATA = "ProgramData": Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows roaming application data directory.
    pub APPDATA: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Directory zsh reads its startup files from.
    ///
    /// `ocx self setup` writes the zsh activation blocks into `$ZDOTDIR` instead of `$HOME`.
    pub ZDOTDIR: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// XDG configuration directory.
    pub XDG_CONFIG_HOME: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// XDG data directory.
    ///
    /// `ocx self setup` writes the nushell autoload file under `$XDG_DATA_HOME/nushell/vendor/autoload/`,
    /// else under `~/.local/share/nushell/vendor/autoload/`, on macOS
    /// `~/Library/Application Support/nushell/vendor/autoload/`.
    pub XDG_DATA_HOME: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// The user's login shell.
    pub SHELL: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows command interpreter; bare `ocx shell` runs it when the shell to open is `cmd`.
    pub COMSPEC: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Executable search path.
    pub PATH: PathList, Foreign, on_invalid = Default, propagation = UserInput;
    /// Windows user name.
    pub USERNAME: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// POSIX user name.
    pub USER: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// POSIX login name.
    pub LOGNAME: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Fixed timestamp for reproducible builds, in seconds since the epoch.
    pub SOURCE_DATE_EPOCH: Integer, Foreign, on_invalid = Default, propagation = UserInput;

    // ── Foreign: coexisting tools ──

    /// Docker credential-store directory, read by the credential helper.
    pub DOCKER_CONFIG: Path, Foreign, reader = Dependency("docker_credential"), on_invalid = Default, propagation = UserInput;
    /// Set by direnv inside an allowed directory.
    pub DIRENV_DIR: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// Set by mise's shell activation.
    pub MISE_SHELL: String, Foreign, on_invalid = Default, propagation = UserInput;
    /// `PATH` before mise's activation changed it.
    pub MISE_ORIG_PATH = "__MISE_ORIG_PATH": PathList, Foreign, on_invalid = Default, propagation = UserInput;

    // ── Foreign: network and TLS ──

    /// HTTP proxy URL.
    pub HTTP_PROXY: String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// HTTP proxy URL, lower-case spelling.
    pub HTTP_PROXY_LOWER = "http_proxy": String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// HTTPS proxy URL.
    pub HTTPS_PROXY: String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// HTTPS proxy URL, lower-case spelling.
    pub HTTPS_PROXY_LOWER = "https_proxy": String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// Proxy URL for every scheme.
    pub ALL_PROXY: String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// Proxy URL for every scheme, lower-case spelling.
    pub ALL_PROXY_LOWER = "all_proxy": String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// Hosts reached without a proxy.
    pub NO_PROXY: String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// Hosts reached without a proxy, lower-case spelling.
    pub NO_PROXY_LOWER = "no_proxy": String, Foreign, reader = Dependency("reqwest"), on_invalid = Default, propagation = UserInput;
    /// CA bundle git uses.
    pub GIT_SSL_CAINFO: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// CA directory git uses.
    pub GIT_SSL_CAPATH: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// CA bundle OpenSSL-style clients use.
    pub SSL_CERT_FILE: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// CA directory OpenSSL-style clients use.
    pub SSL_CERT_DIR: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Temporary directory.
    pub TMPDIR: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Temporary directory on Windows.
    pub TEMP: Path, Foreign, on_invalid = Default, propagation = UserInput;
    /// Temporary directory on Windows, alternate spelling.
    pub TMP: Path, Foreign, on_invalid = Default, propagation = UserInput;
}

#[cfg(test)]
mod tests;
