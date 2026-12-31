// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The public environment manifest and the typed names of its variables.

use std::borrow::Cow;

/// One variable `ocx` documents as public.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct EnvVar {
    pub name: &'static str,
    /// The kind of value it takes, as `cli.json` spells it.
    pub value: &'static str,
    pub summary: &'static str,
    /// Its value stays out of `Debug` and logs.
    pub secret: bool,
}

/// The name of one public environment variable. A value comes only from the constants of this module and from
/// [`EnvPattern::fill`], so a name the contract does not publish is a compile error.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnvName(Cow<'static, str>);

impl EnvName {
    pub(crate) const fn from_static(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    /// The name as the environment spells it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EnvName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A public variable whose name carries one `{...}` placeholder, such as one variable per registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnvPattern(&'static str);

impl EnvPattern {
    pub(crate) const fn from_static(pattern: &'static str) -> Self {
        Self(pattern)
    }

    /// The declared name, placeholder included.
    #[must_use]
    pub fn pattern(&self) -> &'static str {
        self.0
    }

    /// The name with the placeholder replaced by `segment`, exactly as given: the SDK neither changes the case nor
    /// the characters. For a registry, `ocx` reads the registry name with every character outside `[A-Za-z0-9]`
    /// replaced by `_` and the case kept, so `docker.io` is `docker_io`; computing that is the caller's job.
    #[must_use]
    pub fn fill(&self, segment: &str) -> EnvName {
        let (head, rest) = self.0.split_once('{').unwrap_or((self.0, ""));
        let tail = rest.split_once('}').map_or("", |(_, tail)| tail);
        EnvName(Cow::Owned(format!("{head}{segment}{tail}")))
    }
}

/// Every public variable, sorted by name. A child inherits the caller's own environment, the public variables in
/// it included; the SDK adds only what the caller sets.
pub const PUBLIC: &[EnvVar] = &[
    EnvVar {
        name: "OCX_ALLOW_YANKED",
        value: "bool",
        summary: "Boolean — allow a tag resolving to a yanked index entry. Forwarded to child OCX.",
        secret: false,
    },
    EnvVar {
        name: "OCX_ANNOUNCE_GIT_TOKEN",
        value: "string",
        summary: "The push-only forge credential (the secret half of `git push`'s Basic pair).",
        secret: true,
    },
    EnvVar {
        name: "OCX_ANNOUNCE_GIT_USERNAME",
        value: "string",
        summary: "The user half of the git write transport's Basic pair, default `gitlab-ci-token`;",
        secret: false,
    },
    EnvVar {
        name: "OCX_ANNOUNCE_TOKEN",
        value: "string",
        summary: "The API half of the forge credential pair (a forge access token).",
        secret: true,
    },
    EnvVar {
        name: "OCX_AUTH_{REGISTRY}_TOKEN",
        value: "string",
        summary: "Registry token for one registry; `<REGISTRY>` is the registry slug.",
        secret: true,
    },
    EnvVar {
        name: "OCX_AUTH_{REGISTRY}_TYPE",
        value: "choice",
        summary: "Authentication type for one registry.",
        secret: false,
    },
    EnvVar {
        name: "OCX_AUTH_{REGISTRY}_USER",
        value: "string",
        summary: "User name for one registry; `<REGISTRY>` is the registry slug.",
        secret: false,
    },
    EnvVar {
        name: "OCX_BINARY_PIN",
        value: "path",
        summary: "Absolute path to the running `ocx`, set on every spawn so a child OCX starts from that binary, not whatever `$PATH` resolves.",
        secret: false,
    },
    EnvVar {
        name: "OCX_BLOB_DIR",
        value: "path_list",
        summary: "Directories searched, read-only, for the blobs a command needs before it contacts a registry.",
        secret: false,
    },
    EnvVar {
        name: "OCX_CACHE_DIR",
        value: "path",
        summary: "Directory where blobs fetched from a registry are kept for later runs. Mirrors",
        secret: false,
    },
    EnvVar {
        name: "OCX_CEILING_PATH",
        value: "path",
        summary: "Path at which the CWD walk for a project `ocx.toml` stops; relative values join onto the",
        secret: false,
    },
    EnvVar {
        name: "OCX_CONFIG",
        value: "path_list",
        summary: "Paths to explicit configuration files, separated like `PATH` (`:` on Unix, `;` on Windows).",
        secret: false,
    },
    EnvVar {
        name: "OCX_CONSENT_NAMESPACES",
        value: "string",
        summary: "Comma-separated OCI namespaces; a project whose whole lock names sources inside them",
        secret: false,
    },
    EnvVar {
        name: "OCX_CONSENT_PATHS",
        value: "path_list",
        summary: "Project directories (separated like `PATH`) the per-prompt shell hook may activate in",
        secret: false,
    },
    EnvVar {
        name: "OCX_DEFAULT_REGISTRY",
        value: "string",
        summary: "The registry a bare identifier resolves under; outranks `[registry] default`, else",
        secret: false,
    },
    EnvVar {
        name: "OCX_EXTRA_CA_CERTS",
        value: "path_or_pem",
        summary: "Extra CA roots — a path or inline PEM (contains `-----BEGIN`); empty is unset.",
        secret: false,
    },
    EnvVar {
        name: "OCX_FROZEN",
        value: "bool",
        summary: "Boolean — a tag-only reference missing from the local index errors instead of",
        secret: false,
    },
    EnvVar {
        name: "OCX_HOME",
        value: "path",
        summary: "The OCX data root — `$OCX_HOME`, else `~/.ocx`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_IDENTITY_TOKEN",
        value: "string",
        summary: "OIDC bearer token for keyless signing, below `--identity-token-file`/`-stdin`.",
        secret: true,
    },
    EnvVar {
        name: "OCX_INDEX",
        value: "path",
        summary: "Path to the local index directory. Mirrors `--index`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_INSECURE_REGISTRIES",
        value: "host_list",
        summary: "Comma-separated `host[:port]` authorities that may be dialled over plain HTTP.",
        secret: false,
    },
    EnvVar {
        name: "OCX_JOBS",
        value: "integer",
        summary: "Maximum number of root packages pulled in parallel.",
        secret: false,
    },
    EnvVar {
        name: "OCX_KEY_PASSWORD",
        value: "string",
        summary: "Password for an encrypted signing key; never a flag, since `argv` is visible host-wide.",
        secret: true,
    },
    EnvVar {
        name: "OCX_LAZY_MODE",
        value: "choice",
        summary: "Lazy materialization mode (`never` / `always`), the weakest tier of the `lazy-mode` ladder.",
        secret: false,
    },
    EnvVar {
        name: "OCX_LAZY_REPORT",
        value: "choice",
        summary: "Lazy materialization report (`silent` / `progress`); not forwarded, like `OCX_LAZY_MODE`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_LOG_CONSOLE",
        value: "string",
        summary: "Log level for console messages only; outranks `OCX_LOG_LEVEL` there.",
        secret: false,
    },
    EnvVar {
        name: "OCX_LOG_LEVEL",
        value: "string",
        summary: "Log level, as `--log-level` accepts it; the flag wins. Defaults to `info`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_MANAGED_CONFIG",
        value: "string",
        summary: "OCI reference overriding `[managed].source` for this invocation only; empty is unset,",
        secret: false,
    },
    EnvVar {
        name: "OCX_MIRRORS",
        value: "json",
        summary: "JSON object mapping an upstream host to a mirror string or `{\"registry\"?, \"index\"?}`,",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_CODESIGN",
        value: "bool",
        summary: "Boolean — skip ad-hoc code signing of macOS binaries after installation.",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_COMPLETION",
        value: "bool",
        summary: "Boolean — `ocx self activate` skips the shell-completion block.",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_CONFIG",
        value: "bool",
        summary: "Boolean — skip the discovered config-tier chain; every file `--config` and `OCX_CONFIG` name",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_CONFIG_REFRESH",
        value: "bool",
        summary: "Boolean — kill switch for the managed-config background refresh; `ocx config update` still works.",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_CONSENT",
        value: "bool",
        summary: "Boolean — commands that stamp shell-activation consent as a side effect write none;",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_HOOK",
        value: "bool",
        summary: "Boolean — disables the per-prompt shell hook; `ocx self activate` still runs at shell start.",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_MODIFY_PATH",
        value: "bool",
        summary: "Boolean — `ocx self setup` modifies no shell profile. Mirrors `--no-modify-path`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_PROJECT",
        value: "bool",
        summary: "Boolean — skip the CWD walk and `OCX_PROJECT`; explicit `--project` paths still load.",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_UPDATE_CHECK",
        value: "bool",
        summary: "Boolean — kill switch for the background self-update and toolchain drift checks; forwarded to child OCX.",
        secret: false,
    },
    EnvVar {
        name: "OCX_NO_VERIFY",
        value: "bool",
        summary: "Boolean — skip the policy-gated auto-verify and the signed index catalog check; `--verify` and `--no-verify` win. Forwarded to child OCX.",
        secret: false,
    },
    EnvVar {
        name: "OCX_OFFLINE",
        value: "bool",
        summary: "Boolean — disables network access when truthy. Mirrors `--offline`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_PATCHES",
        value: "json",
        summary: "JSON object encoding the resolved `[patches]` config; forwarded only when configured.",
        secret: false,
    },
    EnvVar {
        name: "OCX_PATCH_SNAPSHOT",
        value: "path",
        summary: "Path to the patch snapshot file `ocx patch freeze` writes, whose pinned digests win over live tag lookups.",
        secret: false,
    },
    EnvVar {
        name: "OCX_PROJECT",
        value: "path",
        summary: "Path to an explicit project `ocx.toml`. Mirrors `--project`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_QUIET",
        value: "bool",
        summary: "Boolean — suppresses the stdout report and the transfer progress bars.",
        secret: false,
    },
    EnvVar {
        name: "OCX_RECORDS_DIR",
        value: "path",
        summary: "Directory execution records are written to; absent or empty turns recording off.",
        secret: false,
    },
    EnvVar {
        name: "OCX_RECORDS_NAME",
        value: "string",
        summary: "Filename template for each execution record; forwarded alongside `OCX_RECORDS_DIR`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_REMOTE",
        value: "bool",
        summary: "Boolean — uses the remote index by default when truthy. Mirrors `--remote`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_SELF_UPDATE",
        value: "choice",
        summary: "`RefreshPolicy` wire value for OCX's own update check; beats `[update] self`. Not forwarded.",
        secret: false,
    },
    EnvVar {
        name: "OCX_SIGNING_KEY",
        value: "string",
        summary: "The signing key PEM itself, never a path, for `--key env://OCX_SIGNING_KEY`.",
        secret: true,
    },
    EnvVar {
        name: "OCX_SIGSTORE_TRUSTED_ROOT",
        value: "path",
        summary: "Sigstore trusted root for `ocx package verify` and `ocx package sbom`, the only commands that read it.",
        secret: false,
    },
    EnvVar {
        name: "OCX_TELEMETRY",
        value: "choice",
        summary: "Switch for exporting usage telemetry; unset or empty defers to `[telemetry]` in config.",
        secret: false,
    },
    EnvVar {
        name: "OCX_TELEMETRY_HEADERS",
        value: "string",
        summary: "Headers sent with every telemetry export, `name=value[,name=value...]`; values are",
        secret: true,
    },
    EnvVar {
        name: "OCX_TOOLCHAIN_ACTIVATE",
        value: "choice",
        summary: "Toolchain activation mode (`env` / `bin` / `none`), the weakest tier of the `activate`",
        secret: false,
    },
    EnvVar {
        name: "OCX_TOOLCHAIN_DIR",
        value: "path",
        summary: "Root under which project toolchain homes render — the env tier of `toolchain_dir`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_TOOLCHAIN_PINNED",
        value: "tri_bool",
        summary: "Boolean — composed paths pin to digest roots; the weakest tier of the `pinned` ladder.",
        secret: false,
    },
    EnvVar {
        name: "OCX_TOOLCHAIN_UPDATE",
        value: "choice",
        summary: "`RefreshPolicy` wire value for the toolchain drift check; beats `[update] toolchain`. Not forwarded.",
        secret: false,
    },
    EnvVar {
        name: "OCX_UPDATE_CHECK_INTERVAL",
        value: "string",
        summary: "Throttle interval of the background update checks, such as `12h`, `7 days` or `1d 12h`.",
        secret: false,
    },
    EnvVar {
        name: "OCX_USE_VERSION",
        value: "string",
        summary: "The OCX version that runs a command: a tag, a `sha256:` digest, both joined with `@`, or `none` for the installed OCX.",
        secret: false,
    },
    EnvVar {
        name: "OCX_VENDOR_PATCHES",
        value: "bool",
        summary: "Boolean — `ocx vendor` and `ocx package vendor` apply site patches to the vendored packages. Mirrors `--vendor-patches`.",
        secret: false,
    },
];

/// The variable `OCX_ALLOW_YANKED`.
pub const OCX_ALLOW_YANKED: EnvName = EnvName::from_static("OCX_ALLOW_YANKED");
/// The variable `OCX_ANNOUNCE_GIT_TOKEN`.
pub const OCX_ANNOUNCE_GIT_TOKEN: EnvName = EnvName::from_static("OCX_ANNOUNCE_GIT_TOKEN");
/// The variable `OCX_ANNOUNCE_GIT_USERNAME`.
pub const OCX_ANNOUNCE_GIT_USERNAME: EnvName = EnvName::from_static("OCX_ANNOUNCE_GIT_USERNAME");
/// The variable `OCX_ANNOUNCE_TOKEN`.
pub const OCX_ANNOUNCE_TOKEN: EnvName = EnvName::from_static("OCX_ANNOUNCE_TOKEN");
/// The variable `OCX_AUTH_{REGISTRY}_TOKEN`.
pub const OCX_AUTH_REGISTRY_TOKEN: EnvPattern = EnvPattern::from_static("OCX_AUTH_{REGISTRY}_TOKEN");
/// The variable `OCX_AUTH_{REGISTRY}_TYPE`.
pub const OCX_AUTH_REGISTRY_TYPE: EnvPattern = EnvPattern::from_static("OCX_AUTH_{REGISTRY}_TYPE");
/// The variable `OCX_AUTH_{REGISTRY}_USER`.
pub const OCX_AUTH_REGISTRY_USER: EnvPattern = EnvPattern::from_static("OCX_AUTH_{REGISTRY}_USER");
/// The variable `OCX_BINARY_PIN`.
pub const OCX_BINARY_PIN: EnvName = EnvName::from_static("OCX_BINARY_PIN");
/// The variable `OCX_BLOB_DIR`.
pub const OCX_BLOB_DIR: EnvName = EnvName::from_static("OCX_BLOB_DIR");
/// The variable `OCX_CACHE_DIR`.
pub const OCX_CACHE_DIR: EnvName = EnvName::from_static("OCX_CACHE_DIR");
/// The variable `OCX_CEILING_PATH`.
pub const OCX_CEILING_PATH: EnvName = EnvName::from_static("OCX_CEILING_PATH");
/// The variable `OCX_CONFIG`.
pub const OCX_CONFIG: EnvName = EnvName::from_static("OCX_CONFIG");
/// The variable `OCX_CONSENT_NAMESPACES`.
pub const OCX_CONSENT_NAMESPACES: EnvName = EnvName::from_static("OCX_CONSENT_NAMESPACES");
/// The variable `OCX_CONSENT_PATHS`.
pub const OCX_CONSENT_PATHS: EnvName = EnvName::from_static("OCX_CONSENT_PATHS");
/// The variable `OCX_DEFAULT_REGISTRY`.
pub const OCX_DEFAULT_REGISTRY: EnvName = EnvName::from_static("OCX_DEFAULT_REGISTRY");
/// The variable `OCX_EXTRA_CA_CERTS`.
pub const OCX_EXTRA_CA_CERTS: EnvName = EnvName::from_static("OCX_EXTRA_CA_CERTS");
/// The variable `OCX_FROZEN`.
pub const OCX_FROZEN: EnvName = EnvName::from_static("OCX_FROZEN");
/// The variable `OCX_HOME`.
pub const OCX_HOME: EnvName = EnvName::from_static("OCX_HOME");
/// The variable `OCX_IDENTITY_TOKEN`.
pub const OCX_IDENTITY_TOKEN: EnvName = EnvName::from_static("OCX_IDENTITY_TOKEN");
/// The variable `OCX_INDEX`.
pub const OCX_INDEX: EnvName = EnvName::from_static("OCX_INDEX");
/// The variable `OCX_INSECURE_REGISTRIES`.
pub const OCX_INSECURE_REGISTRIES: EnvName = EnvName::from_static("OCX_INSECURE_REGISTRIES");
/// The variable `OCX_JOBS`.
pub const OCX_JOBS: EnvName = EnvName::from_static("OCX_JOBS");
/// The variable `OCX_KEY_PASSWORD`.
pub const OCX_KEY_PASSWORD: EnvName = EnvName::from_static("OCX_KEY_PASSWORD");
/// The variable `OCX_LAZY_MODE`.
pub const OCX_LAZY_MODE: EnvName = EnvName::from_static("OCX_LAZY_MODE");
/// The variable `OCX_LAZY_REPORT`.
pub const OCX_LAZY_REPORT: EnvName = EnvName::from_static("OCX_LAZY_REPORT");
/// The variable `OCX_LOG_CONSOLE`.
pub const OCX_LOG_CONSOLE: EnvName = EnvName::from_static("OCX_LOG_CONSOLE");
/// The variable `OCX_LOG_LEVEL`.
pub const OCX_LOG_LEVEL: EnvName = EnvName::from_static("OCX_LOG_LEVEL");
/// The variable `OCX_MANAGED_CONFIG`.
pub const OCX_MANAGED_CONFIG: EnvName = EnvName::from_static("OCX_MANAGED_CONFIG");
/// The variable `OCX_MIRRORS`.
pub const OCX_MIRRORS: EnvName = EnvName::from_static("OCX_MIRRORS");
/// The variable `OCX_NO_CODESIGN`.
pub const OCX_NO_CODESIGN: EnvName = EnvName::from_static("OCX_NO_CODESIGN");
/// The variable `OCX_NO_COMPLETION`.
pub const OCX_NO_COMPLETION: EnvName = EnvName::from_static("OCX_NO_COMPLETION");
/// The variable `OCX_NO_CONFIG`.
pub const OCX_NO_CONFIG: EnvName = EnvName::from_static("OCX_NO_CONFIG");
/// The variable `OCX_NO_CONFIG_REFRESH`.
pub const OCX_NO_CONFIG_REFRESH: EnvName = EnvName::from_static("OCX_NO_CONFIG_REFRESH");
/// The variable `OCX_NO_CONSENT`.
pub const OCX_NO_CONSENT: EnvName = EnvName::from_static("OCX_NO_CONSENT");
/// The variable `OCX_NO_HOOK`.
pub const OCX_NO_HOOK: EnvName = EnvName::from_static("OCX_NO_HOOK");
/// The variable `OCX_NO_MODIFY_PATH`.
pub const OCX_NO_MODIFY_PATH: EnvName = EnvName::from_static("OCX_NO_MODIFY_PATH");
/// The variable `OCX_NO_PROJECT`.
pub const OCX_NO_PROJECT: EnvName = EnvName::from_static("OCX_NO_PROJECT");
/// The variable `OCX_NO_UPDATE_CHECK`.
pub const OCX_NO_UPDATE_CHECK: EnvName = EnvName::from_static("OCX_NO_UPDATE_CHECK");
/// The variable `OCX_NO_VERIFY`.
pub const OCX_NO_VERIFY: EnvName = EnvName::from_static("OCX_NO_VERIFY");
/// The variable `OCX_OFFLINE`.
pub const OCX_OFFLINE: EnvName = EnvName::from_static("OCX_OFFLINE");
/// The variable `OCX_PATCHES`.
pub const OCX_PATCHES: EnvName = EnvName::from_static("OCX_PATCHES");
/// The variable `OCX_PATCH_SNAPSHOT`.
pub const OCX_PATCH_SNAPSHOT: EnvName = EnvName::from_static("OCX_PATCH_SNAPSHOT");
/// The variable `OCX_PROJECT`.
pub const OCX_PROJECT: EnvName = EnvName::from_static("OCX_PROJECT");
/// The variable `OCX_QUIET`.
pub const OCX_QUIET: EnvName = EnvName::from_static("OCX_QUIET");
/// The variable `OCX_RECORDS_DIR`.
pub const OCX_RECORDS_DIR: EnvName = EnvName::from_static("OCX_RECORDS_DIR");
/// The variable `OCX_RECORDS_NAME`.
pub const OCX_RECORDS_NAME: EnvName = EnvName::from_static("OCX_RECORDS_NAME");
/// The variable `OCX_REMOTE`.
pub const OCX_REMOTE: EnvName = EnvName::from_static("OCX_REMOTE");
/// The variable `OCX_SELF_UPDATE`.
pub const OCX_SELF_UPDATE: EnvName = EnvName::from_static("OCX_SELF_UPDATE");
/// The variable `OCX_SIGNING_KEY`.
pub const OCX_SIGNING_KEY: EnvName = EnvName::from_static("OCX_SIGNING_KEY");
/// The variable `OCX_SIGSTORE_TRUSTED_ROOT`.
pub const OCX_SIGSTORE_TRUSTED_ROOT: EnvName = EnvName::from_static("OCX_SIGSTORE_TRUSTED_ROOT");
/// The variable `OCX_TELEMETRY`.
pub const OCX_TELEMETRY: EnvName = EnvName::from_static("OCX_TELEMETRY");
/// The variable `OCX_TELEMETRY_HEADERS`.
pub const OCX_TELEMETRY_HEADERS: EnvName = EnvName::from_static("OCX_TELEMETRY_HEADERS");
/// The variable `OCX_TOOLCHAIN_ACTIVATE`.
pub const OCX_TOOLCHAIN_ACTIVATE: EnvName = EnvName::from_static("OCX_TOOLCHAIN_ACTIVATE");
/// The variable `OCX_TOOLCHAIN_DIR`.
pub const OCX_TOOLCHAIN_DIR: EnvName = EnvName::from_static("OCX_TOOLCHAIN_DIR");
/// The variable `OCX_TOOLCHAIN_PINNED`.
pub const OCX_TOOLCHAIN_PINNED: EnvName = EnvName::from_static("OCX_TOOLCHAIN_PINNED");
/// The variable `OCX_TOOLCHAIN_UPDATE`.
pub const OCX_TOOLCHAIN_UPDATE: EnvName = EnvName::from_static("OCX_TOOLCHAIN_UPDATE");
/// The variable `OCX_UPDATE_CHECK_INTERVAL`.
pub const OCX_UPDATE_CHECK_INTERVAL: EnvName = EnvName::from_static("OCX_UPDATE_CHECK_INTERVAL");
/// The variable `OCX_USE_VERSION`.
pub const OCX_USE_VERSION: EnvName = EnvName::from_static("OCX_USE_VERSION");
/// The variable `OCX_VENDOR_PATCHES`.
pub const OCX_VENDOR_PATCHES: EnvName = EnvName::from_static("OCX_VENDOR_PATCHES");

/// Whether `name` is a public variable whose value must stay out of logs and `Debug`. A `{...}` in a declared
/// name stands for one or more characters, and names compare ignoring ASCII case, as the environment does on Windows.
#[must_use]
pub fn is_secret(name: &str) -> bool {
    PUBLIC.iter().any(|var| var.secret && matches_name(var.name, name))
}

fn matches_name(pattern: &str, name: &str) -> bool {
    let Some((literal, rest)) = pattern.split_once('{') else {
        return pattern.eq_ignore_ascii_case(name);
    };
    let Some((_, tail)) = rest.split_once('}') else {
        return false;
    };
    let (Some(head), Some(after)) = (name.get(..literal.len()), name.get(literal.len()..)) else {
        return false;
    };
    if !head.eq_ignore_ascii_case(literal) || after.is_empty() {
        return false;
    }
    after
        .char_indices()
        .skip(1)
        .map(|(index, _)| index)
        .chain(std::iter::once(after.len()))
        .any(|start| after.get(start..).is_some_and(|rest| matches_name(tail, rest)))
}
