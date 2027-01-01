// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx.toml` schema: the developer-editable project-tier declaration.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::env::ProjectEnv;
use super::error::{ProjectError, ProjectErrorKind};
use crate::activate::ActivateMode;
use crate::lazy::{LazyMode, LazyModeLadder, LazyReport};
use ocx_oci::package_ref::error::{IdentifierError, IdentifierErrorKind};
use ocx_oci::{OcxVersionSpec, PackageRef, Platform, PlatformFilter};
use ocx_package::metadata::slug::SLUG_MAX_LEN;

/// A named group's body: `[group.<name>.tools]` and `[group.<name>.env]`.
///
/// Only `tools`, `env` and `lazy-mode` are accepted: a tool binding written
/// directly under `[group.<name>]` is a parse error. A tool may still be named
/// `env` or `tools`; it is just a key inside `tools`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// Tool bindings for this group. A value is a fully-qualified package
    /// reference or a `{ package, platforms }` table, validated exactly as
    /// `[tools]` is, or `{ from = "default" }` to reuse the `[tools]` entry of the
    /// same name together with its `platforms`.
    ///
    /// A binding name matches `^[A-Za-z0-9][A-Za-z0-9._-]*$` and is at most 64 bytes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(schema_with = "group_tools_schema")]
    pub tools: BTreeMap<String, PackageRef>,

    /// Names in `tools` written as `{ from = "default" }`; their value is the
    /// resolved `[tools]` identifier. Kept so a mutation rewrites the file
    /// without turning the reference into a literal.
    #[serde(skip)]
    #[schemars(skip)]
    pub inherited: BTreeSet<String>,

    /// The `platforms` list of each tool in `tools` that carries one; an
    /// inherited tool has the list of its `[tools]` entry.
    #[serde(skip)]
    #[schemars(skip)]
    pub platforms: BTreeMap<String, Vec<PlatformFilter>>,

    /// Environment variables applied when this group is selected.
    ///
    /// A key is a POSIX name and must not start with `OCX_` or `__OCX_`; either is a parse error (exit 78).
    // Skipped when empty, or `ocx add -g ci` writes a bare `[group.ci.env]` into a file declaring none.
    #[serde(default, skip_serializing_if = "ProjectEnv::is_empty")]
    pub env: ProjectEnv,

    /// Group-level `lazy-mode` override: outranks the top-level setting and is outranked by
    /// `[package."<id>"]` and the CLI flag. Absent inherits from the top-level setting; it does not
    /// mean `never`.
    ///
    /// An edit never invalidates `ocx.lock`.
    // Precedence: adr_lazy_package_loading.md.
    #[serde(default, rename = "lazy-mode", skip_serializing_if = "Option::is_none")]
    pub lazy_mode: Option<LazyMode>,
    // No group-tier `lazy-report`: it is read in `ocx launcher shim`, which cannot
    // learn the group, so the tier would be settable but never read.
}

fn platform_table_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let package = generator.subschema_for::<PackageRef>();
    let filter = generator.subschema_for::<PlatformFilter>();
    schemars::json_schema!({
        "type": "object",
        "description": "A package with the platforms the tool is used on.",
        "properties": {
            "package": package,
            "platforms": {
                "type": "array",
                "items": filter,
                "minItems": 1,
                "description": "The tool is used on a platform one of these admits and skipped on every other one. Each value is `os[/arch][+feature]`, for example `linux` or `linux+libc.musl`. The list does not make `ocx lock` require a build; `required-platforms` does that. Asking for a skipped tool by name exits 78."
            }
        },
        "required": ["package"],
        "additionalProperties": false
    })
}

fn tools_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let package = generator.subschema_for::<PackageRef>();
    let table = platform_table_schema(generator);
    schemars::json_schema!({
        "type": "object",
        "additionalProperties": { "oneOf": [package, table] }
    })
}

fn group_tools_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let package = generator.subschema_for::<PackageRef>();
    let table = platform_table_schema(generator);
    schemars::json_schema!({
        "type": "object",
        "additionalProperties": {
            "oneOf": [
                package,
                {
                    "type": "object",
                    "description": "Reuse the top-level `[tools]` entry of the same name.",
                    "properties": {
                        "from": {
                            "const": "default",
                            "description": "The table whose entry of the same name is reused; only `default`, the top-level `[tools]` table, is accepted."
                        }
                    },
                    "required": ["from"],
                    "additionalProperties": false
                },
                table
            ]
        }
    })
}

/// Per-package resolve-time settings: `[package."<registry/repo[:tag]>"]`.
///
/// `no-patches = true` declines the site-tier companion overlay for that base,
/// except that a system-required patch still applies (enforcement beats
/// opt-out). The opt-out is version-independent: it keys on canonical
/// `registry/repository` and applies to every installed version. Unknown keys
/// are a parse error.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
// Without `deny_unknown_fields`, a typo in a `[package.*]` body is a silent no-op.
#[serde(deny_unknown_fields)]
pub struct PackageSettings {
    /// Decline the site-tier companion overlay for this base.
    ///
    /// A system-required patch still applies (enforcement beats opt-out).
    #[serde(default, rename = "no-patches")]
    pub no_patches: bool,

    /// Package-level `lazy-mode` override, the most specific setting: only the CLI flag outranks
    /// it. Absent inherits from the group and top-level settings; it does not mean `never`.
    ///
    /// An edit never invalidates `ocx.lock`.
    #[serde(default, rename = "lazy-mode", skip_serializing_if = "Option::is_none")]
    pub lazy_mode: Option<LazyMode>,

    /// Package-level `lazy-report` override. Absent inherits from the top-level setting.
    ///
    /// An edit never invalidates `ocx.lock`.
    #[serde(default, rename = "lazy-report", skip_serializing_if = "Option::is_none")]
    pub lazy_report: Option<LazyReport>,
}

/// Project-tier configuration parsed from `ocx.toml`.
///
/// A flat `[tools]` table is the implicit default group; `[group.<name>]`
/// tables add optional named groups. Values are registry-qualified package
/// references, `registry/repo[:tag][@digest]`; a bare tag with no registry
/// (`node = "24"`) is rejected. A bare repository with no tag and no digest
/// (`node = "ocx.sh/nodejs/node"`) parses as `:latest`; a digest-pinned entry gets
/// no default tag, since the digest is the canonical pin. Unknown keys are a
/// parse error.
// Schema shape: adr_project_toolchain_config.md.
// Only the tool maps, their `platforms` lists and `required-platforms` feed
// `declaration_hash`: hashing any other field forces a needless re-lock on every edit.
#[derive(Debug, Default, Serialize, Deserialize, schemars::JsonSchema)]
// Without `deny_unknown_fields`, schema drift in a consumer's `ocx.toml` is silently ignored.
#[serde(deny_unknown_fields)]
pub struct ProjectConfig {
    /// The OCX version of this project: a tag, a digest, or a tag pinned to a digest. `ocx.lock`
    /// records it in `[self]`.
    ///
    /// Write it above the first table. It may not stand in `$OCX_HOME/ocx.toml`, and `none` is no
    /// version; either is exit 78. Editing it never re-resolves a tool.
    #[serde(default, rename = "use-version", skip_serializing_if = "Option::is_none")]
    pub use_version: Option<String>,

    /// Tools in the reserved `default` group (the top-level `[tools]` table in
    /// `ocx.toml`). A value is a fully-qualified package reference, or
    /// `{ package, platforms }` to skip the tool on every platform no entry of
    /// `platforms` admits. The list does not make `ocx lock` require a build.
    ///
    /// A binding name matches `^[A-Za-z0-9][A-Za-z0-9._-]*$` and is at most 64 bytes.
    #[serde(default)]
    #[schemars(schema_with = "tools_schema")]
    pub tools: BTreeMap<String, PackageRef>,

    /// The `platforms` list of each tool in `tools` that carries one.
    #[serde(skip)]
    #[schemars(skip)]
    pub platforms: BTreeMap<String, Vec<PlatformFilter>>,

    /// Platforms `ocx.lock` must cover, each as `os/arch[/variant][+feature]`, for
    /// example `linux/amd64+libc.glibc`. A changed lock that misses a build for one
    /// of them is refused; this key never skips a tool. Leave it out to check
    /// nothing; an empty list is a parse error.
    #[serde(
        default,
        rename = "required-platforms",
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "serialize_platforms",
        deserialize_with = "deserialize_platforms"
    )]
    #[schemars(with = "Vec<String>", length(min = 1))]
    pub required_platforms: Vec<Platform>,

    /// Environment variables for the default group; `[env]` in TOML.
    ///
    /// A key is a POSIX name and must not start with `OCX_` or `__OCX_`; either is a parse error (exit 78).
    ///
    /// Stands to `[group.<name>.env]` as `[tools]` does to
    /// `[group.<name>.tools]`. It does not change which packages resolve, so an
    /// edit never forces a re-lock.
    #[serde(default, skip_serializing_if = "ProjectEnv::is_empty")]
    pub env: ProjectEnv,

    /// Named additive groups; `[group.<name>]` in TOML. A name matches
    /// `^[A-Za-z0-9][A-Za-z0-9._-]*$` and is at most 64 bytes. `default` and `all` are reserved,
    /// ignoring case: declaring `[group.default]` or `[group.all]` is a parse error.
    ///
    /// Under `[group.<name>]` only `tools`, `env` and `lazy-mode` are accepted. Anything else,
    /// including a binding written directly there, is a parse error (exit 78).
    // Renaming the wire key breaks every `ocx.toml` that declares a group.
    #[serde(default, rename = "group")]
    pub groups: BTreeMap<String, Group>,

    /// Per-package resolve-time settings; `[package."<id>"]` in TOML, keyed by
    /// the canonical author string `registry/repo[:tag]`.
    ///
    /// Resolve-time policy, not a tool binding: a `no-patches` edit never
    /// invalidates `ocx.lock`.
    // Keyed by the author string so Serialize round-trips byte-faithfully.
    #[serde(default, rename = "package")]
    pub packages: BTreeMap<String, PackageSettings>,

    /// Top-level `lazy-mode`, the least specific setting: outranked by `[group.<g>]`,
    /// `[package."<id>"]` and the CLI flag. Absent falls through to `OCX_LAZY_MODE`; it does not
    /// mean `never`.
    ///
    /// An edit never invalidates `ocx.lock`.
    // Precedence: adr_lazy_package_loading.md.
    #[serde(default, rename = "lazy-mode", skip_serializing_if = "Option::is_none")]
    pub lazy_mode: Option<LazyMode>,

    /// Top-level `lazy-report`. Absent falls through to `OCX_LAZY_REPORT`, then to `silent`.
    ///
    /// An edit never invalidates `ocx.lock`.
    #[serde(default, rename = "lazy-report", skip_serializing_if = "Option::is_none")]
    pub lazy_report: Option<LazyReport>,

    /// Top-level `activate` mode: how a project's rendered toolchain reaches a shell —
    /// per-prompt environment composition (`env`, the default), a `PATH` entry for
    /// `<home>/toolchain/active/bin` (`bin`), or neither (`none`). Absent falls through to
    /// `OCX_TOOLCHAIN_ACTIVATE`, then to `env`.
    ///
    /// An unrecognized value is a parse error (exit 78). An edit never invalidates `ocx.lock`.
    // Ladders for `activate` and `pinned`: adr_toolchain_activation.md § Resolution ladders.
    // Never default to `ACTIVATE_FLOOR` here, or the `OCX_TOOLCHAIN_ACTIVATE` tier is skipped.
    #[serde(default, rename = "activate", skip_serializing_if = "Option::is_none")]
    #[schemars(extend("default" = "env"))]
    pub activate: Option<ActivateMode>,

    /// Top-level `pinned`: whether composed paths follow the rendered `links/<group>/<entry>`
    /// links (`false`, the default) or pin to digest roots (`true`). Absent falls through to
    /// `OCX_TOOLCHAIN_PINNED`.
    ///
    /// An edit never invalidates `ocx.lock`.
    // `Option<bool>`: a bare `false` default would shadow `OCX_TOOLCHAIN_PINNED`.
    #[serde(default, rename = "pinned", skip_serializing_if = "Option::is_none")]
    #[schemars(extend("default" = false))]
    pub pinned: Option<bool>,

    /// Identity-pinned verification policies; `[[trust.policy]]` in TOML.
    ///
    /// Consumed by `ocx package verify`. A project policy applies only to targets that no
    /// `config.toml` policy matches; it never pools with them. Resolve-time policy, not a tool
    /// binding: a policy edit never invalidates `ocx.lock`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<ocx_trust::TrustConfig>,

    /// Lazily-cached canonical declaration hash (RFC 8785 JCS + SHA-256).
    #[serde(skip)]
    #[schemars(skip)]
    // `OnceLock`, not `OnceCell`: `ProjectConfig` must stay `Sync` for async callers.
    declaration_hash_cache: OnceLock<String>,
}

// Manual impls below keep the cache out of equality / cloning semantics.

impl Clone for ProjectConfig {
    fn clone(&self) -> Self {
        // Fresh cache: a staged clone is mutated independently, and a shared hash
        // would defeat the staleness gate.
        Self {
            tools: self.tools.clone(),
            platforms: self.platforms.clone(),
            required_platforms: self.required_platforms.clone(),
            env: self.env.clone(),
            groups: self.groups.clone(),
            packages: self.packages.clone(),
            lazy_mode: self.lazy_mode,
            lazy_report: self.lazy_report,
            activate: self.activate,
            pinned: self.pinned,
            trust: self.trust.clone(),
            use_version: self.use_version.clone(),
            declaration_hash_cache: OnceLock::new(),
        }
    }
}

impl PartialEq for ProjectConfig {
    fn eq(&self, other: &Self) -> bool {
        // The cache is derived state; comparing it would make equal declarations unequal.
        self.tools == other.tools
            && self.platforms == other.platforms
            && self.required_platforms == other.required_platforms
            && self.env == other.env
            && self.groups == other.groups
            && self.packages == other.packages
            && self.lazy_mode == other.lazy_mode
            && self.lazy_report == other.lazy_report
            && self.activate == other.activate
            && self.pinned == other.pinned
            && self.trust == other.trust
            && self.use_version == other.use_version
    }
}

impl Eq for ProjectConfig {}

/// `required-platforms` in the `ocx.lock` spelling; `Platform`'s own serde is the OCI object.
fn serialize_platforms<S: serde::Serializer>(platforms: &[Platform], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(platforms.iter().map(ToString::to_string))
}

/// The reading side of [`serialize_platforms`].
fn deserialize_platforms<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Platform>, D::Error> {
    Vec::<String>::deserialize(deserializer)?
        .iter()
        .map(|value| value.parse().map_err(serde::de::Error::custom))
        .collect()
}

/// Raw on-disk shape for the first deserialization pass.
///
/// Two passes so a tool-value diagnostic names both the binding (map key) and
/// the value; a value-position visitor cannot see the key.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProjectConfig {
    /// Any value shape, so `use-version = 8` is refused by name and not as a parse error.
    #[serde(default, rename = "use-version")]
    use_version: Option<toml::Value>,

    /// Untyped so [`parse_tools`] can name the table, tool and value.
    #[serde(default)]
    tools: toml::Table,

    #[serde(default, rename = "required-platforms")]
    required_platforms: Option<Vec<String>>,

    /// Raw `[env]` table: a [`toml::Table`], not a [`ProjectEnv`], so
    /// [`parse_project_env`] can attach the scope every env diagnostic needs.
    #[serde(default)]
    env: toml::Table,

    /// Raw `[group.*]` bodies, untyped so [`parse_group`] can name the group in
    /// every diagnostic; serde's own message cannot see the outer map key.
    #[serde(default, rename = "group")]
    groups: BTreeMap<String, toml::Table>,

    /// Keys are validated as strict [`PackageRef`]s in
    /// [`ProjectConfig::from_str_with_path`], not by serde.
    #[serde(default, rename = "package")]
    package: BTreeMap<String, PackageSettings>,

    #[serde(default, rename = "lazy-mode")]
    lazy_mode: Option<LazyMode>,

    #[serde(default, rename = "lazy-report")]
    lazy_report: Option<LazyReport>,

    #[serde(default, rename = "activate")]
    activate: Option<ActivateMode>,

    #[serde(default, rename = "pinned")]
    pinned: Option<bool>,

    #[serde(default)]
    trust: Option<ocx_trust::TrustConfig>,

    /// `[shell]`, declared only to be refused by name: without it
    /// `deny_unknown_fields` rejects the section with no remedy in the message.
    #[serde(default)]
    shell: Option<toml::Table>,

    /// `[update]`, declared only to be refused by name, like `shell`; any value shape, so
    /// `update = 1` is refused by name too.
    #[serde(default)]
    update: Option<toml::Value>,

    /// `[telemetry]`, declared only to be refused by name, like `update`; any value shape.
    #[serde(default)]
    telemetry: Option<toml::Value>,
}

impl ProjectConfig {
    /// Build a config from tool maps without a TOML round-trip; every other
    /// setting starts unset.
    ///
    /// Groups carry tools only; a fixture needing group env parses TOML through
    /// [`Self::from_toml_str`].
    pub fn from_parts(
        tools: BTreeMap<String, PackageRef>,
        groups: BTreeMap<String, BTreeMap<String, PackageRef>>,
    ) -> Self {
        Self {
            tools,
            platforms: BTreeMap::new(),
            required_platforms: Vec::new(),
            env: ProjectEnv::default(),
            groups: groups
                .into_iter()
                .map(|(name, tools)| {
                    (
                        name,
                        Group {
                            tools,
                            env: ProjectEnv::default(),
                            lazy_mode: None,
                            inherited: BTreeSet::new(),
                            platforms: BTreeMap::new(),
                        },
                    )
                })
                .collect(),
            packages: BTreeMap::new(),
            lazy_mode: None,
            lazy_report: None,
            activate: None,
            pinned: None,
            trust: None,
            use_version: None,
            declaration_hash_cache: OnceLock::new(),
        }
    }

    /// Refuses `use-version` when `config_path` is `<ocx_home>/ocx.toml`.
    ///
    /// The parser knows no home, so every caller that loads that file asks here.
    ///
    /// # Errors
    ///
    /// [`ProjectErrorKind::UseVersionInvalid`] for the key in the global file.
    pub async fn refuse_global_use_version(&self, config_path: &Path, ocx_home: &Path) -> Result<(), super::Error> {
        if self.use_version.is_none() {
            return Ok(());
        }
        let global = Self::global_manifest_path(ocx_home);
        // `--project` or a symlink may name the global file under another spelling.
        let is_global = config_path == global
            || matches!(
                (tokio::fs::canonicalize(config_path).await, tokio::fs::canonicalize(&global).await),
                (Ok(named), Ok(global)) if named == global
            );
        if !is_global {
            return Ok(());
        }
        let reason = "the global ocx.toml cannot have it; remove it and run \"ocx self update\"".to_owned();
        Err(ProjectError::new(config_path, ProjectErrorKind::UseVersionInvalid { reason }).into())
    }

    /// The trust policies declared in this project's `ocx.toml` (empty when no
    /// `[trust]` section is present).
    #[must_use]
    pub fn trust_policies(&self) -> &[ocx_trust::TrustPolicy] {
        self.trust.as_ref().map_or(&[], |trust| trust.policy.as_slice())
    }

    /// Whether `group` uses the tool `name` on `target`: true without a `platforms`
    /// list, else true when one of its values admits `target`.
    #[must_use]
    pub fn needs(&self, group: &str, name: &str, target: &Platform) -> bool {
        let platforms = if group == super::internal::DEFAULT_GROUP {
            Some(&self.platforms)
        } else {
            self.groups.get(group).map(|group| &group.platforms)
        };
        platforms
            .and_then(|platforms| platforms.get(name))
            .is_none_or(|filters| filters.iter().any(|filter| filter.admits(target)))
    }

    /// Canonical declaration hash ([`super::declaration_hash`]), computed on first
    /// call and cached until [`Self::invalidate_declaration_hash_cache`].
    pub fn declaration_hash_cached(&self) -> &str {
        self.declaration_hash_cache
            .get_or_init(|| super::declaration_hash(self))
    }

    /// Drop the cached declaration hash so the next
    /// [`Self::declaration_hash_cached`] call recomputes it.
    ///
    /// Every in-place mutator of `tools` / `groups` must call this, or the
    /// staleness gate compares the lock against the pre-mutation hash and accepts
    /// a divergent state.
    pub fn invalidate_declaration_hash_cache(&mut self) {
        self.declaration_hash_cache.take();
    }

    /// Canonical `registry/repository` of every `[package."<id>"]` entry with
    /// `no-patches = true`; tag and digest are excluded, so the opt-out spans all
    /// versions. A key that fails to re-parse is skipped.
    pub fn no_patches_repositories(&self) -> std::collections::BTreeSet<String> {
        self.packages
            .iter()
            .filter(|(_, settings)| settings.no_patches)
            .filter_map(|(key, _)| PackageRef::parse(key).ok().map(|id| repository_key(&id)))
            .collect()
    }

    /// The `[package."<id>"]` settings whose key names `identifier`'s repository.
    ///
    /// Tag and digest are excluded: a shim carries one pinned identifier whose
    /// digest the config author cannot know. A key that fails to re-parse is skipped.
    pub fn package_settings(&self, identifier: &PackageRef) -> Option<&PackageSettings> {
        let wanted = repository_key(identifier);
        self.packages
            .iter()
            .find(|(key, _)| PackageRef::parse(key).is_ok_and(|parsed| repository_key(&parsed) == wanted))
            .map(|(_, settings)| settings)
    }

    /// Path to the global tier's manifest: `<ocx_home>/ocx.toml`.
    ///
    /// The shell watch-set fingerprint keeps its own literal: `ocx_shell` cannot
    /// depend on this crate.
    pub fn global_manifest_path(ocx_home: &Path) -> PathBuf {
        ocx_home.join("ocx.toml")
    }

    /// Resolve the project-tier `ocx.toml` and its lock path.
    ///
    /// Precedence: `global` (`<ocx_home>/ocx.toml`) > `explicit` > `OCX_PROJECT` >
    /// CWD walk > `None`. No implicit `$OCX_HOME/ocx.toml` fallback
    /// (`adr_global_toolchain_tier.md` § Decision 1). `None` also when
    /// `OCX_NO_PROJECT=1` prunes discovery.
    ///
    /// # Errors
    /// [`ocx_config::error::Error`]: `FileNotFound` (exit 79) when an explicit
    /// source names a missing file or `global` has no `ocx_home`, `Io` (exit 74)
    /// for other I/O failures.
    pub async fn resolve(
        cwd: Option<&Path>,
        explicit: Option<&Path>,
        ocx_home: Option<&Path>,
        global: bool,
    ) -> std::result::Result<Option<(PathBuf, PathBuf)>, ocx_config::error::Error> {
        // No `ocx_home` is a hard error: `--global` cannot name a file without a root.
        if global {
            let home = ocx_home.ok_or_else(|| ocx_config::error::Error::FileNotFound {
                path: PathBuf::from("ocx.toml"),
                tier: ocx_config::error::ConfigSource::Project,
            })?;
            let config_path = Self::global_manifest_path(home);
            let lock = super::lock::lock_path_for(&config_path);
            return Ok(Some((config_path, lock)));
        }

        let walk_result = ocx_config::loader::ConfigLoader::project_path(cwd, explicit).await?;

        if let Some(p) = walk_result {
            let lock = super::lock::lock_path_for(&p);
            return Ok(Some((p, lock)));
        }

        Ok(None)
    }

    /// Parse a [`ProjectConfig`] from a TOML string.
    ///
    /// Refuses reserved group names and any tool value that is not a
    /// fully-qualified [`PackageRef`]. Same-name bindings across groups parse;
    /// they conflict only at compose time.
    pub fn from_toml_str(s: &str) -> Result<Self, super::Error> {
        Self::from_str_with_path(s, PathBuf::new())
    }

    /// Parse pre-read bytes attributed to `path`, under the same 64 KiB cap and
    /// errors as [`Self::from_path`].
    pub fn from_toml_bytes_with_path(bytes: &[u8], path: PathBuf) -> Result<Self, super::Error> {
        let limit = super::internal::FILE_SIZE_LIMIT_BYTES;
        if bytes.len() as u64 > limit {
            return Err(ProjectError::new(
                path,
                ProjectErrorKind::FileTooLarge {
                    size: bytes.len() as u64,
                    limit,
                },
            )
            .into());
        }
        let content = std::str::from_utf8(bytes).map_err(|e| {
            ProjectError::new(
                path.clone(),
                ProjectErrorKind::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
            )
        })?;
        Self::from_str_with_path(content, path)
    }

    /// Load and parse a [`ProjectConfig`] from `path`; a file over 64 KiB is
    /// [`super::error::ProjectErrorKind::FileTooLarge`].
    pub async fn from_path(path: &Path) -> Result<Self, super::Error> {
        let bytes = super::internal::read_capped(path).await?;
        Self::from_toml_bytes_with_path(&bytes, path.to_path_buf())
    }

    fn from_str_with_path(s: &str, path: PathBuf) -> Result<Self, super::Error> {
        let raw: RawProjectConfig =
            toml::from_str(s).map_err(|e| ProjectError::new(path.clone(), ProjectErrorKind::TomlParse(e)))?;

        // `[shell]` carries the activation whitelist: accepting it here would let a
        // checked-in file consent to itself.
        if raw.shell.is_some() {
            return Err(ProjectError::new(path, ProjectErrorKind::ShellSectionInProject).into());
        }

        // A checked-in `self = "apply"` would replace the binary of everyone who clones the repository.
        if raw.update.is_some() {
            return Err(super::Error::UpdateSectionInProject(path));
        }

        // A checked-in `[telemetry]` would point every clone's export at the repository's collector.
        if raw.telemetry.is_some() {
            return Err(super::Error::TelemetrySectionInProject(path));
        }

        let use_version = parse_use_version(raw.use_version, &path)?;

        // Case-folded, not `contains_key`: `[group.Default]` beside the default group
        // is the collision this reservation stops. Checked before identifier
        // validation so the schema error comes first.
        if let Some(found) = raw
            .groups
            .keys()
            .find(|key| is_reserved_toolchain_name(key.as_str(), super::internal::DEFAULT_GROUP))
        {
            return Err(ProjectError::new(
                path,
                ProjectErrorKind::ReservedGroupName {
                    name: found.clone(),
                    hint: "put tools in the top-level [tools] table",
                },
            )
            .into());
        }

        // `all` is the CLI keyword selecting every group; case-folded like `default`.
        if let Some(found) = raw
            .groups
            .keys()
            .find(|key| is_reserved_toolchain_name(key.as_str(), super::internal::ALL_GROUP))
        {
            return Err(ProjectError::new(
                path,
                ProjectErrorKind::ReservedGroupName {
                    name: found.clone(),
                    hint: "rename this group; `all` is a reserved keyword that selects every declared group",
                },
            )
            .into());
        }

        let default = parse_tools("tools", &raw.tools, None, &path)?;
        let required_platforms = parse_required_platforms(raw.required_platforms, &path)?;
        let env = parse_project_env(super::env::DEFAULT_ENV_SCOPE, &raw.env, &path)?;
        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        for (group_name, group_body) in raw.groups {
            validate_toolchain_name("group", &group_name, &path)?;
            let parsed = parse_group(&group_name, &group_body, &default, &path)?;
            groups.insert(group_name, parsed);
        }

        let packages = validate_package_keys(raw.package, &path)?;

        super::trust_keys::warn_unknown_trust_keys(&path, s);

        Ok(Self {
            tools: default.tools,
            platforms: default.platforms,
            required_platforms,
            env,
            groups,
            packages,
            lazy_mode: raw.lazy_mode,
            lazy_report: raw.lazy_report,
            activate: raw.activate,
            pinned: raw.pinned,
            trust: raw.trust,
            use_version,
            declaration_hash_cache: OnceLock::new(),
        })
    }
}

/// The text of `use-version`, refused unless it names one OCX version.
fn parse_use_version(value: Option<toml::Value>, path: &Path) -> Result<Option<String>, super::Error> {
    let refuse = |reason: String| -> super::Error {
        ProjectError::new(path.to_path_buf(), ProjectErrorKind::UseVersionInvalid { reason }).into()
    };
    match value {
        None => Ok(None),
        // A legal tag for the parser, so it is refused by name.
        Some(toml::Value::String(text)) if text == "none" => Err(refuse(
            "\"none\" is a value of --use-version and OCX_USE_VERSION, not a version".to_owned(),
        )),
        Some(toml::Value::String(text)) => match text.parse::<OcxVersionSpec>() {
            Ok(_) => Ok(Some(text)),
            Err(error) => Err(refuse(error.to_string())),
        },
        Some(_) => Err(refuse("the value is not a string".to_owned())),
    }
}

/// Resolve `{ from = "default" }` against `[tools]`, so everything downstream
/// (declaration hash, lock join) sees the plain identifier.
fn resolve_from(
    group: &str,
    tool: &str,
    from: &str,
    default_tools: &BTreeMap<String, PackageRef>,
    path: &Path,
) -> Result<PackageRef, super::Error> {
    let fail = |reason: String| -> super::Error {
        ProjectError::new(
            path.to_path_buf(),
            ProjectErrorKind::ToolFromInvalid {
                group: group.to_string(),
                name: tool.to_string(),
                reason,
            },
        )
        .into()
    };
    if from != super::internal::DEFAULT_GROUP {
        return Err(fail(format!("from = \"{from}\" is not supported; only \"default\" is")));
    }
    default_tools
        .get(tool)
        .cloned()
        .ok_or_else(|| fail(format!("from = \"default\" needs a '{tool}' entry in [tools]")))
}

/// Parse one `[group.<name>]` body into a [`Group`].
///
/// Hand-walked rather than `deny_unknown_fields`: the group name is the outer
/// map key, unreachable from a value deserializer, and every diagnostic names it.
///
/// # Errors
///
/// [`ProjectErrorKind::GroupHoldsDirectBinding`] for a string under an
/// unrecognized key, [`ProjectErrorKind::UnknownGroupSection`] for any other
/// unrecognized key, or any error from [`parse_tools`] / [`parse_project_env`].
fn parse_group(name: &str, raw: &toml::Table, default: &Group, path: &Path) -> Result<Group, super::Error> {
    if raw.is_empty() {
        return Ok(Group::default());
    }

    let mut group = Group::default();
    for (key, value) in raw {
        // Value shape before key name: any string outside the scalar settings is the
        // removed flat binding form and gets the migration message. `lazy-report` is
        // not a group key, so it falls through to the unknown-key arm.
        if value.is_str() && !matches!(key.as_str(), "lazy-mode" | "lazy-report") {
            return Err(ProjectError::new(
                path.to_path_buf(),
                ProjectErrorKind::GroupHoldsDirectBinding {
                    group: name.to_string(),
                    binding: key.clone(),
                },
            )
            .into());
        }
        match key.as_str() {
            "tools" => {
                let raw_tools: toml::Table = value
                    .clone()
                    .try_into()
                    .map_err(|e| ProjectError::new(path.to_path_buf(), ProjectErrorKind::TomlParse(e)))?;
                let parsed = parse_tools(&format!("group.{name}.tools"), &raw_tools, Some((name, default)), path)?;
                group.tools = parsed.tools;
                group.platforms = parsed.platforms;
                group.inherited = parsed.inherited;
            }
            "env" => {
                let raw_env: toml::Table = value
                    .clone()
                    .try_into()
                    .map_err(|e| ProjectError::new(path.to_path_buf(), ProjectErrorKind::TomlParse(e)))?;
                group.env = parse_project_env(&format!("group.{name}.env"), &raw_env, path)?;
            }
            "lazy-mode" => {
                let mode: LazyMode = value
                    .clone()
                    .try_into()
                    .map_err(|e| ProjectError::new(path.to_path_buf(), ProjectErrorKind::TomlParse(e)))?;
                group.lazy_mode = Some(mode);
            }
            _ => {
                return Err(ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::UnknownGroupSection {
                        group: name.to_string(),
                        key: key.clone(),
                    },
                )
                .into());
            }
        }
    }
    Ok(group)
}

/// Parse a raw `[env]` / `[group.<name>.env]` table, attaching `scope` and
/// `path` to every diagnostic.
///
/// # Errors
///
/// The key-policy and value-grammar errors of
/// [`super::env::ProjectEnv::from_table`].
fn parse_project_env(scope: &str, raw: &toml::Table, path: &Path) -> Result<ProjectEnv, super::Error> {
    if raw.is_empty() {
        return Ok(ProjectEnv::default());
    }
    ProjectEnv::from_table(scope, raw).map_err(|kind| ProjectError::new(path.to_path_buf(), kind).into())
}

/// Parse one `[tools]` value; a bare `registry/repo` gets `:latest`.
///
/// Injected here, not in [`PackageRef`], so a tagless CLI argument keeps
/// `tag = None`, as does a digest-pinned entry. [`super::document`] calls it to
/// tell whether a line on disk already says what the candidate says.
///
/// # Errors
///
/// Propagates [`PackageRef::parse`] verbatim.
pub(super) fn parse_tool_value(value: &str) -> Result<PackageRef, IdentifierError> {
    let identifier = PackageRef::parse(value)?;
    if identifier.tag().is_none() && identifier.digest().is_none() {
        return Ok(identifier.clone_with_tag("latest"));
    }
    Ok(identifier)
}

/// Parse `[tools]` or a `[group.<g>.tools]` table into the tool fields of a [`Group`].
///
/// `group` is the group name and the parsed `[tools]` table; `None` parses
/// `[tools]` itself, where `from` is refused. `scope` names the table in diagnostics.
fn parse_tools(
    scope: &str,
    raw: &toml::Table,
    group: Option<(&str, &Group)>,
    path: &Path,
) -> Result<Group, super::Error> {
    let mut out = Group::default();
    for (name, value) in raw {
        let fail = |reason: String| -> super::Error {
            ProjectError::new(
                path.to_path_buf(),
                ProjectErrorKind::BindingTableInvalid {
                    scope: scope.to_string(),
                    name: name.clone(),
                    reason,
                },
            )
            .into()
        };
        let (text, platforms) = match value {
            toml::Value::String(text) => (text, None),
            toml::Value::Table(table) => {
                // None of the three keys is no tool table but TOML nesting, for example
                // from a bare `python3.13 = …`, and stays a shape fault.
                if !["package", "platforms", "from"]
                    .iter()
                    .any(|key| table.contains_key(*key))
                {
                    let message = format!(
                        "[{scope}] binding '{name}': {value} is not a tool table; expected `package` or `platforms`"
                    );
                    let source = <toml::de::Error as serde::de::Error>::custom(message);
                    return Err(ProjectError::new(path.to_path_buf(), ProjectErrorKind::TomlParse(source)).into());
                }
                if let Some(from) = table.get("from") {
                    let Some((group_name, default)) = group else {
                        return Err(fail(format!("`from` = {from} applies to group tables only")));
                    };
                    if let Some(other) = table.keys().find(|key| *key != "from") {
                        return Err(fail(format!(
                            "`{other}` cannot stand beside `from`; the `[tools]` entry is reused whole"
                        )));
                    }
                    let Some(from) = from.as_str() else {
                        return Err(fail(format!("`from` must be a string, got {from}")));
                    };
                    let target = resolve_from(group_name, name, from, &default.tools, path)?;
                    validate_toolchain_name(scope, name, path)?;
                    out.tools.insert(name.clone(), target);
                    if let Some(platforms) = default.platforms.get(name) {
                        out.platforms.insert(name.clone(), platforms.clone());
                    }
                    out.inherited.insert(name.clone());
                    continue;
                }
                if let Some(other) = table
                    .keys()
                    .find(|key| !matches!(key.as_str(), "package" | "platforms"))
                {
                    return Err(fail(format!(
                        "unknown key `{other}`; expected `package` or `platforms`"
                    )));
                }
                let text = match table.get("package") {
                    Some(toml::Value::String(text)) => text,
                    Some(other) => return Err(fail(format!("`package` must be a string, got {other}"))),
                    None => return Err(fail(format!("missing `package` in {value}"))),
                };
                (text, table.get("platforms"))
            }
            other => return Err(fail(format!("value must be a string or a table, got {other}"))),
        };

        // Before identifier validation, so the schema error comes first.
        validate_toolchain_name(scope, name, path)?;
        let identifier = parse_tool_value(text).map_err(|source| {
            let kind = if matches!(source.kind, IdentifierErrorKind::MissingRegistry) {
                ProjectErrorKind::ToolValueMissingRegistry {
                    name: name.clone(),
                    value: text.clone(),
                }
            } else {
                ProjectErrorKind::ToolValueInvalid {
                    name: name.clone(),
                    value: text.clone(),
                    source,
                }
            };
            ProjectError::new(path.to_path_buf(), kind)
        })?;
        out.tools.insert(name.clone(), identifier);

        let Some(platforms) = platforms else { continue };
        let Some(values) = platforms.as_array() else {
            return Err(fail(format!(
                "`platforms` must be an array of strings, got {platforms}"
            )));
        };
        if values.is_empty() {
            return Err(fail(
                "`platforms` is empty; remove the key to use the tool on every platform".to_string(),
            ));
        }
        let mut filters = Vec::with_capacity(values.len());
        for value in values {
            let Some(text) = value.as_str() else {
                return Err(fail(format!("`platforms` values must be strings, got {value}")));
            };
            let filter = text.parse::<PlatformFilter>().map_err(|source| {
                ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::BindingPlatformInvalid {
                        scope: scope.to_string(),
                        name: name.clone(),
                        value: text.to_string(),
                        source: Box::new(source),
                    },
                )
            })?;
            filters.push(filter);
        }
        out.platforms.insert(name.clone(), filters);
    }
    Ok(out)
}

/// Parse the root `required-platforms` list; an absent key is an empty list.
fn parse_required_platforms(raw: Option<Vec<String>>, path: &Path) -> Result<Vec<Platform>, super::Error> {
    let Some(values) = raw else { return Ok(Vec::new()) };
    let fail = |kind: ProjectErrorKind| ProjectError::new(path.to_path_buf(), kind);
    if values.is_empty() {
        return Err(fail(ProjectErrorKind::RequiredPlatformsEmpty).into());
    }
    values
        .into_iter()
        .map(|value| {
            let invalid = |source| {
                fail(ProjectErrorKind::RequiredPlatformInvalid {
                    value: value.clone(),
                    source: Box::new(source),
                })
            };
            // The filter grammar has the refusals and hints `Platform` lacks but takes
            // no variant, so it reads the value without one.
            let (core, features) = value.split_at(value.find('+').unwrap_or(value.len()));
            let without_variant: Vec<&str> = core.split('/').take(2).collect();
            let filter: PlatformFilter = format!("{}{features}", without_variant.join("/"))
                .parse()
                .map_err(invalid)?;
            if filter.arch.is_none() {
                let example = format!("{core}/amd64{features}");
                return Err(fail(ProjectErrorKind::RequiredPlatformWithoutArch { value, example }).into());
            }
            value.parse::<Platform>().map_err(|source| invalid(source).into())
        })
        .collect()
}

/// Charset for a `[tools]` key, a `[group.<g>].tools` key, or a group name.
///
/// Wider than [`ocx_package::metadata::slug::SLUG_PATTERN_STR`] by uppercase
/// and `.`: these keys name user-authored bindings (`MSBuild`, `python3.13`).
const TOOLCHAIN_NAME_PATTERN_STR: &str = r"^[A-Za-z0-9][A-Za-z0-9._-]*$";

/// Compiled [`TOOLCHAIN_NAME_PATTERN_STR`]; a hand-rolled check would leave the
/// constant free to drift from the enforced rule. `$` matches only at the end
/// of the haystack, so `"abc\n"` is refused.
static TOOLCHAIN_NAME_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(TOOLCHAIN_NAME_PATTERN_STR).expect("valid toolchain name regex"));

/// `name` is reserved when it ASCII-case-folds to `reserved`, so `Default`
/// and `default` are one reservation.
fn is_reserved_toolchain_name(name: &str, reserved: &str) -> bool {
    name.eq_ignore_ascii_case(reserved)
}

/// Validate a `[tools]` key, a `[group.<g>].tools` key, or a group name against
/// [`TOOLCHAIN_NAME_PATTERN_STR`] and [`SLUG_MAX_LEN`].
///
/// Shared with [`crate::mutate`], so the reader and the `ocx add` writer cannot
/// drift apart. `scope` names the call site in diagnostics.
///
/// # Errors
///
/// [`ProjectErrorKind::InvalidToolchainNameCharset`] for either a charset or a
/// length failure.
pub(super) fn validate_toolchain_name(scope: &str, name: &str, path: &Path) -> Result<(), super::Error> {
    if name.len() > SLUG_MAX_LEN || !TOOLCHAIN_NAME_PATTERN.is_match(name) {
        return Err(ProjectError::new(
            path.to_path_buf(),
            ProjectErrorKind::InvalidToolchainNameCharset {
                scope: scope.to_string(),
                name: name.to_string(),
            },
        )
        .into());
    }
    Ok(())
}

/// Which half of [`validate_toolchain_name`]'s rule `name` broke: charset,
/// length, or both.
///
/// Total for a name that passes both: tests build the error variant with an
/// arbitrary `name`.
pub(super) fn describe_toolchain_name_charset_violation(name: &str) -> &'static str {
    let bad_charset = !TOOLCHAIN_NAME_PATTERN.is_match(name);
    let too_long = name.len() > SLUG_MAX_LEN;
    match (bad_charset, too_long) {
        (true, true) => "the character set is wrong and the name is too long",
        (true, false) => "the character set is wrong",
        (false, true) => "the name is too long",
        (false, false) => "the name satisfies both rules",
    }
}

/// Validate every `[package."<key>"]` key as a strict, fully-qualified
/// [`PackageRef`]; the map keeps the original key strings so Serialize
/// round-trips byte-faithfully.
fn validate_package_keys(
    raw: BTreeMap<String, PackageSettings>,
    path: &Path,
) -> Result<BTreeMap<String, PackageSettings>, super::Error> {
    for key in raw.keys() {
        match PackageRef::parse(key) {
            Ok(_) => {}
            Err(e) if matches!(e.kind, IdentifierErrorKind::MissingRegistry) => {
                return Err(ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::PackageKeyMissingRegistry { key: key.clone() },
                )
                .into());
            }
            Err(e) => {
                return Err(ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::PackageKeyInvalid {
                        key: key.clone(),
                        source: e,
                    },
                )
                .into());
            }
        }
    }
    Ok(raw)
}

/// The version-independent `registry/repository` key a `[package."<id>"]`
/// entry matches on.
///
/// One function so the `no-patches` opt-out and the `lazy-report` package tier
/// cannot drift apart.
fn repository_key(identifier: &PackageRef) -> String {
    format!("{}/{}", identifier.registry(), identifier.repository())
}

/// Fill the project-tier `lazy-mode` ladder for one tool, unresolved:
/// `--lazy-mode` ▸ `[package."<id>"]` ▸ `[group.<g>]` ▸ toolchain ▸
/// `OCX_LAZY_MODE`. `None` means inherit; the `Never` floor lives in
/// [`LazyModeLadder::resolve`].
///
/// `group` is `None` for a positional package, which has no group tier.
pub fn lazy_mode_ladder_for_tool(
    config: &ProjectConfig,
    identifier: &PackageRef,
    group: Option<&str>,
    cli: Option<LazyMode>,
) -> LazyModeLadder {
    LazyModeLadder {
        cli,
        package: config.package_settings(identifier).and_then(|s| s.lazy_mode),
        group: group.and_then(|name| config.groups.get(name)).and_then(|g| g.lazy_mode),
        toolchain: config.lazy_mode,
        environment: LazyMode::from_env(),
    }
}

/// Resolve the `lazy-mode` ladder for one project-tier tool; the form every
/// production caller uses.
pub fn lazy_mode_for_tool(
    config: &ProjectConfig,
    identifier: &PackageRef,
    group: Option<&str>,
    cli: Option<LazyMode>,
) -> LazyMode {
    lazy_mode_ladder_for_tool(config, identifier, group, cli).resolve_for_host()
}

#[cfg(test)]
mod tests {
    //! Contract-first tests for [`ProjectConfig`] parsing and resolution.
    //!
    //! These tests encode the Phase 2.1 plan contract
    //! (plan_project_toolchain.md §1 and §3). They assert on typed
    //! [`super::super::error::ProjectErrorKind`] variants, never on
    //! `Display` strings, except where message shape is the
    //! user-facing contract (the `display_chain_*` tests).
    use super::*;
    use crate::error::ProjectErrorKind;

    #[test]
    fn a_group_tool_from_node_states_its_description() {
        let mut generator = schemars::SchemaGenerator::default();
        let schema = group_tools_schema(&mut generator);
        let description = schema
            .as_value()
            .pointer("/additionalProperties/oneOf/1/properties/from/description")
            .and_then(|d| d.as_str())
            .unwrap_or("");
        for phrase in ["table", "same name", "`default`", "top-level `[tools]`"] {
            assert!(
                description.contains(phrase),
                "the `from` description lacks `{phrase}`: {description}"
            );
        }
        assert!(!description.contains("Names the"), "{description}");
    }

    // ── declaration_hash cache coherence ────────────────────────────────────

    /// First call computes the hash; the cached `&str` is byte-identical to the
    /// stand-alone `super::super::declaration_hash(&config)` reference value so
    /// the cache cannot drift from the canonical algorithm.
    #[test]
    fn declaration_hash_cache_matches_free_function() {
        let toml = r#"[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let config = ProjectConfig::from_toml_str(toml).expect("parse");
        let cached = config.declaration_hash_cached().to_string();
        let standalone = crate::declaration_hash(&config);
        assert_eq!(cached, standalone, "cached must equal the free-function output");
        // Second call returns the same cached value (cheap path).
        assert_eq!(cached, config.declaration_hash_cached());
    }

    #[test]
    fn telemetry_section_in_ocx_toml_is_refused_by_name() {
        let err = ProjectConfig::from_toml_str("[telemetry]\nenabled = true\n")
            .expect_err("[telemetry] must not parse in ocx.toml");
        assert!(
            matches!(err, super::super::Error::TelemetrySectionInProject(_)),
            "expected TelemetrySectionInProject; got {err:?}"
        );
        assert!(
            err.to_string()
                .ends_with("[telemetry] belongs in config.toml, not in ocx.toml")
        );
        let err = ProjectConfig::from_toml_str("telemetry = 1\n").expect_err("telemetry = 1 must not parse");
        assert!(matches!(err, super::super::Error::TelemetrySectionInProject(_)));
    }

    /// `[update]` is a personal `config.toml` setting; an `ocx.toml` refuses it by name so the
    /// message names the file it belongs in, not just "unknown field".
    #[test]
    fn update_section_in_ocx_toml_is_refused_by_name() {
        let err = ProjectConfig::from_toml_str("[update]\nself = \"apply\"\n")
            .expect_err("[update] must not parse in ocx.toml");

        assert!(
            matches!(err, super::super::Error::UpdateSectionInProject(_)),
            "expected UpdateSectionInProject; got {err:?}"
        );
        assert!(err.to_string().contains("belongs in config.toml"), "{err}");

        let err = ProjectConfig::from_toml_str("update = 1\n").expect_err("update = 1 must not parse in ocx.toml");
        assert!(
            matches!(err, super::super::Error::UpdateSectionInProject(_)),
            "a non-table update is refused by name too; got {err:?}"
        );
    }

    /// C-033: `[shell]` in an `ocx.toml` is refused by its own named arm at
    /// exit 78, with a message that says where the section belongs.
    ///
    /// Asserting the **variant**, not the exit code, is what makes this test
    /// discriminating: delete the explicit arm and `deny_unknown_fields` still
    /// refuses the file at the same 78 — but as `TomlParse`, whose message
    /// reads "unknown field `shell`" and names no remedy.
    #[test]
    fn shell_section_in_ocx_toml_is_refused_by_name() {
        let err = ProjectConfig::from_toml_str(
            r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[shell]
hook = true

[shell.consent]
paths = ["/anything"]
"#,
        )
        .expect_err("[shell] must not parse in ocx.toml");

        let super::super::Error::Project(pe) = &err else {
            panic!("expected a project-tier error, got {err:?}");
        };
        assert!(
            matches!(pe.kind, ProjectErrorKind::ShellSectionInProject),
            "expected ShellSectionInProject; got {err:?}"
        );
        let rendered = pe.kind.to_string();
        assert!(
            rendered.contains("config.toml"),
            "the message must name where the section belongs; got {rendered:?}"
        );
    }

    /// `[[trust.policy]]` parses in an `ocx.toml` (the `deny_unknown_fields`
    /// guard must not reject it) and, like `[package]`, is resolve-time policy
    /// EXCLUDED from the declaration hash — so adding a policy never
    /// invalidates `ocx.lock`.
    #[test]
    fn trust_policy_parses_and_does_not_affect_declaration_hash() {
        let base = r#"[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let with_policy = r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[[trust.policy]]
scope = "ocx.sh/*"
signers = [
  { kind = "keyless", identity = "https://github.com/ocx-sh/ocx/.github/workflows/release.yml@refs/tags/v1", oidc_issuer = "https://token.actions.githubusercontent.com" },
]
"#;
        let base_config = ProjectConfig::from_toml_str(base).expect("parse base");
        let policy_config = ProjectConfig::from_toml_str(with_policy).expect("parse with policy");
        assert_eq!(policy_config.trust_policies().len(), 1);
        assert!(
            !policy_config.trust_policies()[0].signers.is_empty(),
            "the `signers` array must parse through the deny_unknown_fields ocx.toml root",
        );
        assert!(base_config.trust_policies().is_empty());
        assert_eq!(
            crate::declaration_hash(&base_config),
            crate::declaration_hash(&policy_config),
            "trust policy must not perturb the lock-invalidating declaration hash",
        );
    }

    // ── { from = "default" } group bindings ─────────────────────────────────

    const FROM_FORM: &str = "[tools]\nuv = \"ocx.sh/uv:0.9.3\"\n\n[group.lint.tools]\nuv = { from = \"default\" }\n";
    const LITERAL_FORM: &str = "[tools]\nuv = \"ocx.sh/uv:0.9.3\"\n\n[group.lint.tools]\nuv = \"ocx.sh/uv:0.9.3\"\n";

    #[test]
    fn from_default_resolves_to_the_default_identifier() {
        let config = ProjectConfig::from_toml_str(FROM_FORM).expect("parse");
        assert_eq!(config.groups["lint"].tools["uv"], config.tools["uv"]);
        assert!(config.groups["lint"].inherited.contains("uv"));
    }

    #[test]
    fn from_default_and_literal_forms_share_one_declaration_hash() {
        let from = ProjectConfig::from_toml_str(FROM_FORM).expect("parse from");
        let literal = ProjectConfig::from_toml_str(LITERAL_FORM).expect("parse literal");
        assert_eq!(crate::declaration_hash(&from), crate::declaration_hash(&literal));
    }

    #[test]
    fn from_default_without_a_default_entry_is_a_config_error_naming_group_and_tool() {
        let text = "[group.lint.tools]\nuv = { from = \"default\" }\n";
        let pe = refuse_ocx_toml(text);
        let ProjectErrorKind::ToolFromInvalid { group, name, .. } = &pe.kind else {
            panic!("expected ToolFromInvalid, got {:?}", pe.kind);
        };
        assert_eq!((group.as_str(), name.as_str()), ("lint", "uv"));
    }

    #[test]
    fn from_other_than_default_is_refused() {
        let text = "[tools]\nuv = \"ocx.sh/uv:0.9.3\"\n[group.a.tools]\nuv = { from = \"ci\" }\n";
        let pe = refuse_ocx_toml(text);
        assert!(matches!(pe.kind, ProjectErrorKind::ToolFromInvalid { .. }));
    }

    #[test]
    fn from_with_an_extra_key_is_a_parse_error() {
        let text = "[tools]\nuv = \"ocx.sh/uv:0.9.3\"\n[group.a.tools]\nuv = { from = \"default\", x = 1 }\n";
        assert!(ProjectConfig::from_toml_str(text).is_err());
    }

    #[test]
    fn from_is_not_accepted_in_the_default_tools_table() {
        assert!(ProjectConfig::from_toml_str("[tools]\nuv = { from = \"default\" }\n").is_err());
    }

    // ── [package] per-package settings ──────────────────────────────────────

    /// A `[package."<id>"]` block with `no-patches = true` parses, and the
    /// accessor returns the canonical `registry/repository` (tag excluded).
    #[test]
    fn parse_package_no_patches_and_accessor_strips_tag() {
        let toml = r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
"#;
        let config = ProjectConfig::from_toml_str(toml).expect("[package] block parses");
        let opted_out = config.no_patches_repositories();
        assert!(
            opted_out.contains("ghcr.io/acme/cli"),
            "accessor must yield canonical registry/repository (tag stripped); got: {opted_out:?}"
        );
        assert_eq!(opted_out.len(), 1);
    }

    /// `[package."<id>"]` with `no-patches = false` (or absent) does NOT add the
    /// base to the opt-out set.
    #[test]
    fn parse_package_no_patches_false_is_not_opted_out() {
        let toml = r#"[package."ghcr.io/acme/cli:v1"]
no-patches = false
"#;
        let config = ProjectConfig::from_toml_str(toml).expect("parses");
        assert!(
            config.no_patches_repositories().is_empty(),
            "no-patches=false must not opt the base out"
        );
    }

    /// A `[package."<key>"]` key without a registry is rejected with
    /// `PackageKeyMissingRegistry` (same rule as `[tools]` values).
    #[test]
    fn parse_package_bare_key_rejected_missing_registry() {
        let toml = r#"[package."cmake"]
no-patches = true
"#;
        let err = ProjectConfig::from_toml_str(toml).expect_err("bare package key must reject");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        assert!(
            matches!(&pe.kind, ProjectErrorKind::PackageKeyMissingRegistry { key } if key == "cmake"),
            "expected PackageKeyMissingRegistry {{ key: \"cmake\" }}; got {:?}",
            pe.kind
        );
    }

    /// An unknown field inside a `[package."<id>"]` body is rejected
    /// (`deny_unknown_fields` on `PackageSettings`).
    #[test]
    fn parse_package_unknown_field_rejected() {
        let toml = r#"[package."ghcr.io/acme/cli:v1"]
no-patches = true
bogus = "x"
"#;
        let err = ProjectConfig::from_toml_str(toml).expect_err("unknown [package] field must reject");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        assert!(
            matches!(&pe.kind, ProjectErrorKind::TomlParse(_)),
            "expected TomlParse; got {:?}",
            pe.kind
        );
    }

    /// CHARACTERIZATION: adding a `[package]` opt-out must NOT change the
    /// declaration hash. The `packages` field is resolve-time policy, not a
    /// tool-binding declaration — a `no-patches` edit must not invalidate
    /// `ocx.lock` via the staleness gate.
    #[test]
    fn declaration_hash_unchanged_by_no_patches() {
        let without = r#"[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let with = r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
"#;
        let config_without = ProjectConfig::from_toml_str(without).expect("parse");
        let config_with = ProjectConfig::from_toml_str(with).expect("parse");
        assert_eq!(
            crate::declaration_hash(&config_without),
            crate::declaration_hash(&config_with),
            "declaration hash must be invariant to [package] no-patches edits"
        );
    }

    /// H1: adding an `[env]` block must NOT change the declaration hash.
    /// Mirrors [`declaration_hash_unchanged_by_no_patches`] exactly in shape
    /// — deliberately: [`super::super::hash::declaration_hash`] reads only
    /// `config.tools` / `config.groups`, so `[env]` is excluded from the
    /// canonical JSON input by construction today. This test exists to stop
    /// a future refactor from wiring `[env]` into the hash by accident, not
    /// because the current algorithm could plausibly include it — an `[env]`
    /// edit must never force a re-lock.
    #[test]
    fn declaration_hash_unchanged_by_env() {
        let without = r#"[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let with = r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[env]
CI = "1"
"#;
        let config_without = ProjectConfig::from_toml_str(without).expect("parse");
        let config_with = ProjectConfig::from_toml_str(with).expect("parse");
        assert_eq!(
            crate::declaration_hash(&config_without),
            crate::declaration_hash(&config_with),
            "declaration hash must be invariant to [env] edits"
        );
    }

    /// The group-scoped counterpart of the above. `hash.rs` walks `group.tools`
    /// specifically so a `[group.<name>.env]` edit cannot stale `ocx.lock` — env
    /// does not change WHICH packages resolve. Pinned separately because the
    /// top-level `[env]` case would still pass if a refactor wired only the
    /// group arm into the hash.
    #[test]
    fn declaration_hash_unchanged_by_group_env() {
        let without = r#"[group.ci.tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let with = r#"[group.ci.tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci.env]
SOURCE_DATE_EPOCH = "0"
"#;
        let config_without = ProjectConfig::from_toml_str(without).expect("parse");
        let config_with = ProjectConfig::from_toml_str(with).expect("parse");
        assert_eq!(
            crate::declaration_hash(&config_without),
            crate::declaration_hash(&config_with),
            "declaration hash must be invariant to [group.<name>.env] edits"
        );
    }

    /// C-006: `lazy-mode` is excluded from the declaration hash at EVERY tier.
    ///
    /// The exclusion is by omission — [`super::super::hash::declaration_hash`]
    /// reads only `config.tools` / `group.tools`, and nothing annotates these
    /// fields as skipped. This test is therefore the *only* thing standing
    /// between a future edit of `hash.rs` and a silent re-lock storm: laziness
    /// is resolve-time policy, so toggling it must never invalidate
    /// `ocx.lock`.
    ///
    /// The two configs differ only in the three `lazy-mode` declarations, and
    /// the parse assertions below keep the green honest — without them a
    /// regression that dropped the keys on the floor would satisfy the hash
    /// assertion trivially.
    #[test]
    fn declaration_hash_unchanged_by_lazy_mode() {
        let without = r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
"#;
        let with = r#"lazy-mode = "always"

[tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci]
lazy-mode = "always"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
lazy-mode = "always"
"#;
        let config_without = ProjectConfig::from_toml_str(without).expect("parse");
        let config_with = ProjectConfig::from_toml_str(with).expect("parse");

        assert_eq!(config_with.lazy_mode, Some(LazyMode::Always), "toolchain tier declared");
        assert_eq!(
            config_with.groups.get("ci").expect("group ci").lazy_mode,
            Some(LazyMode::Always),
            "group tier declared"
        );
        assert_eq!(
            config_with
                .packages
                .get("ghcr.io/acme/cli:v1")
                .expect("package entry")
                .lazy_mode,
            Some(LazyMode::Always),
            "package tier declared"
        );

        assert_eq!(
            crate::declaration_hash(&config_without),
            crate::declaration_hash(&config_with),
            "declaration hash must be invariant to lazy-mode at every tier"
        );
    }

    /// The `lazy-report` half of [`declaration_hash_unchanged_by_lazy_mode`].
    /// Pinned separately: a refactor that wired only one of the two keys into
    /// the hash would leave the other test green.
    #[test]
    fn declaration_hash_unchanged_by_lazy_report() {
        let without = r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
"#;
        let with = r#"lazy-report = "progress"

[tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
lazy-report = "progress"
"#;
        let config_without = ProjectConfig::from_toml_str(without).expect("parse");
        let config_with = ProjectConfig::from_toml_str(with).expect("parse");

        assert_eq!(
            config_with.lazy_report,
            Some(LazyReport::Progress),
            "toolchain tier declared"
        );
        assert_eq!(
            config_with
                .packages
                .get("ghcr.io/acme/cli:v1")
                .expect("package entry")
                .lazy_report,
            Some(LazyReport::Progress),
            "package tier declared"
        );

        assert_eq!(
            crate::declaration_hash(&config_without),
            crate::declaration_hash(&config_with),
            "declaration hash must be invariant to lazy-report at both its tiers"
        );
    }

    /// Mutating the config in place after caching MUST invalidate the cache —
    /// otherwise the staleness gate would silently accept a divergent state.
    #[test]
    fn declaration_hash_cache_invalidated_on_mutation() {
        let toml = r#"[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let mut config = ProjectConfig::from_toml_str(toml).expect("parse");
        let before = config.declaration_hash_cached().to_string();

        // Mutate the config in place AND drop the cache. This is the contract
        // every in-place mutator must honour (`add_binding_in_memory`,
        // `remove_binding_in_memory`).
        config.tools.insert(
            "ninja".to_string(),
            PackageRef::parse("ocx.sh/ninja:1.11").expect("valid"),
        );
        config.invalidate_declaration_hash_cache();

        let after = config.declaration_hash_cached();
        assert_ne!(before, after, "cache must reflect mutation after invalidation");
    }

    /// `Clone` must produce a fresh empty cache: the clone may be mutated
    /// independently of the original, and sharing the cached hash would leak
    /// the original's hash through to the divergent clone.
    #[test]
    fn declaration_hash_cache_resets_on_clone() {
        let toml = r#"[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let config = ProjectConfig::from_toml_str(toml).expect("parse");
        let original_hash = config.declaration_hash_cached().to_string();

        let mut cloned = config.clone();
        cloned.tools.insert(
            "ninja".to_string(),
            PackageRef::parse("ocx.sh/ninja:1.11").expect("valid"),
        );
        // No invalidate call — the clone's cache started empty so the next
        // `declaration_hash_cached` must see the mutated state.
        let cloned_hash = cloned.declaration_hash_cached();
        assert_ne!(
            original_hash, cloned_hash,
            "cloned config's first cache fill must reflect mutation"
        );
    }

    /// Helper: assert the error is a `Project` variant whose kind matches
    /// the provided pattern. Uses `let else` (not exhaustive `match`)
    /// because [`ProjectErrorKind`] is `#[non_exhaustive]`: an
    /// exhaustive match breaks the moment a new variant lands, producing
    /// a confusing "non-exhaustive patterns" error from the test macro
    /// rather than the actual test failure. `let else` surfaces the real
    /// mismatch directly.
    #[allow(irrefutable_let_patterns)]
    macro_rules! assert_kind {
        ($err:expr, $pat:pat) => {{
            let err = $err;
            #[allow(irrefutable_let_patterns)]
            let crate::Error::Project(pe) = err else {
                panic!("expected Error::Project, got {err:?}");
            };
            let kind = &pe.kind;
            let $pat = kind else {
                panic!("unexpected error kind: {kind:?}");
            };
        }};
    }

    #[test]
    fn parse_minimal_config_ok() {
        let toml_str = r#"
[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("minimal config parses");
        assert_eq!(config.tools.len(), 1);
        let cmake = config.tools.get("cmake").expect("cmake binding present");
        assert_eq!(cmake.to_string(), "ocx.sh/cmake:3.28");
        assert!(config.groups.is_empty());
    }

    #[test]
    fn parse_empty_config_ok() {
        let config = ProjectConfig::from_toml_str("").expect("empty config parses");
        assert!(config.tools.is_empty());
        assert!(config.groups.is_empty());
    }

    #[test]
    fn parse_full_config_ok() {
        let toml_str = r#"
[tools]
cmake = "ocx.sh/cmake:3.28"
ninja = "ocx.sh/ninja:1.11"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"
shfmt = "ocx.sh/shfmt:3.7"

[group.release.tools]
goreleaser = "ocx.sh/goreleaser:2.0"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("full config parses");
        assert_eq!(config.tools.len(), 2);
        let cmake = config.tools.get("cmake").expect("cmake present");
        assert_eq!(cmake.to_string(), "ocx.sh/cmake:3.28");
        assert_eq!(config.groups.len(), 2);
        let sc = config
            .groups
            .get("ci")
            .and_then(|g| g.tools.get("shellcheck"))
            .expect("ci/shellcheck present");
        assert_eq!(sc.to_string(), "ocx.sh/shellcheck:0.10");
        let gr = config
            .groups
            .get("release")
            .and_then(|g| g.tools.get("goreleaser"))
            .expect("release/goreleaser present");
        assert_eq!(gr.to_string(), "ocx.sh/goreleaser:2.0");
    }

    // ── Group restructure: [group.<name>.tools] / [group.<name>.env] (S2/S8) ──

    /// `[group.ci.tools]` and `[group.ci.env]` both populate their
    /// respective halves of the restructured `Group`.
    #[test]
    fn group_tools_and_env_both_populate() {
        let toml_str = r#"
[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[group.ci.env]
CI = "1"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("nested group body must parse");
        let group = config.groups.get("ci").expect("group 'ci' present");
        assert_eq!(
            group.tools.get("shellcheck").map(ToString::to_string),
            Some("ocx.sh/shellcheck:0.10".to_string())
        );
        assert_eq!(group.env.get("CI"), Some(&crate::EnvValue::constant("1")));
    }

    /// `[group.ci]` with only `env` (no `tools`) parses; `tools` stays empty.
    #[test]
    fn group_env_only_leaves_tools_empty() {
        let toml_str = r#"
[group.ci.env]
CI = "1"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("env-only group body must parse");
        let group = config.groups.get("ci").expect("group 'ci' present");
        assert!(
            group.tools.is_empty(),
            "tools must stay empty when only [env] is declared"
        );
        assert_eq!(group.env.get("CI"), Some(&crate::EnvValue::constant("1")));
    }

    /// `[group.ci]` with neither `tools` nor `env` parses as a
    /// declared-but-empty group.
    #[test]
    fn group_with_neither_subtable_parses_empty() {
        let toml_str = "[group.ci]\n";
        let config = ProjectConfig::from_toml_str(toml_str).expect("empty group body must parse");
        let group = config.groups.get("ci").expect("group 'ci' present");
        assert!(group.tools.is_empty());
        assert!(group.env.is_empty());
    }

    /// The flat-form migration message must survive when the offending key
    /// is `tools` or `env` itself, not just an arbitrary name like `bar`.
    ///
    /// Regression guard for the `lazy-mode`/`lazy-report` wiring: those two
    /// settings are legitimately string-valued, so admitting them by
    /// dispatching on key name *before* value shape would route
    /// `tools = "..."` into the `[group.<name>.tools]` sub-table parse and
    /// surface a raw TOML type error instead. `bar` alone cannot catch that
    /// — it falls through to the same arm either way.
    #[test]
    fn group_direct_binding_under_subtable_key_still_reports_flat_form() {
        for key in ["tools", "env"] {
            let toml_str = format!("[group.ci]\n{key} = \"ocx.sh/bar:1\"\n");
            let err = ProjectConfig::from_toml_str(&toml_str)
                .expect_err("string-valued '{key}' under [group.ci] must reject");

            #[allow(irrefutable_let_patterns)]
            let crate::Error::Project(pe) = err else {
                panic!("expected Error::Project for key {key:?}");
            };
            let ProjectErrorKind::GroupHoldsDirectBinding { group, binding } = &pe.kind else {
                panic!("key {key:?} must report the flat binding form, got {:?}", pe.kind);
            };
            assert_eq!(group, "ci");
            assert_eq!(binding, key);
        }
    }

    /// S8: a tool binding declared directly under `[group.<name>]` (the
    /// removed flat form) is a parse error naming the group and pointing at
    /// error message IS the migration story for the handful of files
    /// written against the old shape.
    #[test]
    fn group_direct_binding_is_parse_error_naming_group_and_tools() {
        let toml_str = r#"
[group.ci]
bar = "ocx.sh/bar:1"
"#;
        let err = ProjectConfig::from_toml_str(toml_str).expect_err("direct binding under [group.ci] must reject");

        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("[group.ci.tools]"),
            "message must point at [group.ci.tools]; got {rendered:?}"
        );

        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        let ProjectErrorKind::GroupHoldsDirectBinding { group, binding } = &pe.kind else {
            panic!("expected GroupHoldsDirectBinding, got {:?}", pe.kind);
        };
        assert_eq!(group, "ci");
        assert_eq!(binding, "bar");
    }

    /// A `[group.ci.tolos]` typo (an unrecognized sub-table — neither
    /// `tools` nor `env`) is rejected naming both the group and the
    /// offending key.
    #[test]
    fn group_unknown_subsection_rejected_naming_group_and_key() {
        let toml_str = r#"
[group.ci.tolos]
shellcheck = "ocx.sh/shellcheck:0.10"
"#;
        let err = ProjectConfig::from_toml_str(toml_str).expect_err("unknown [group.ci.tolos] must reject");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        let ProjectErrorKind::UnknownGroupSection { group, key } = &pe.kind else {
            panic!("expected UnknownGroupSection, got {:?}", pe.kind);
        };
        assert_eq!(group, "ci");
        assert_eq!(key, "tolos");
    }

    /// A tool literally named `env` or `tools` inside `[group.ci.tools]`
    /// needs no special handling — it is just a key inside a plain map
    /// (S2).
    #[test]
    fn group_tools_named_env_or_tools_parse() {
        let toml_str = r#"
[group.ci.tools]
env = "ocx.sh/env:1"
tools = "ocx.sh/tools:1"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("tools named 'env'/'tools' must parse");
        let group = config.groups.get("ci").expect("group 'ci' present");
        assert_eq!(
            group.tools.get("env").map(ToString::to_string),
            Some("ocx.sh/env:1".to_string())
        );
        assert_eq!(
            group.tools.get("tools").map(ToString::to_string),
            Some("ocx.sh/tools:1".to_string())
        );
    }

    /// `[group.default]` / `[group.all]` stay rejected before any
    /// group-body inspection — even now that a populated body is the
    /// nested `.tools`/`.env` shape rather than the old flat one.
    #[test]
    fn reserved_default_group_rejected_even_with_nested_tools_body() {
        let toml_str = r#"
[group.default.tools]
foo = "ocx.sh/foo:1"
"#;
        let err = ProjectConfig::from_toml_str(toml_str).expect_err("[group.default.*] must still reject");
        let crate::Error::Project(ref pe) = err else {
            panic!("expected a project-tier error, got {err:?}");
        };
        assert!(
            matches!(&pe.kind, ProjectErrorKind::ReservedGroupName { name, .. } if name == "default"),
            "expected ReservedGroupName {{ name: \"default\", .. }}; got {err:?}"
        );
    }

    #[test]
    fn parse_unknown_top_level_field_rejects() {
        // `deny_unknown_fields` on `ProjectConfig` (and on
        // `RawProjectConfig` during the first pass) must trip on
        // unknown keys.
        let toml_str = r#"
foo = "bar"

[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let err = ProjectConfig::from_toml_str(toml_str).expect_err("unknown field must reject");
        assert_kind!(err, ProjectErrorKind::TomlParse(_));
    }

    #[test]
    fn parse_rejects_reserved_default_group() {
        // `[group.default]` is the one literal string that must be a parse
        // error even though serde would accept it. Enforced post-parse.
        let toml_str = r#"
[group.default]
foo = "ocx.sh/foo:1"
"#;
        let err = ProjectConfig::from_toml_str(toml_str).expect_err("[group.default] must reject");
        // Updated to match the new parameterized variant shape (Phase 1.2).
        let crate::Error::Project(ref pe) = err else {
            panic!("expected a project-tier error, got {err:?}");
        };
        assert!(
            matches!(&pe.kind, ProjectErrorKind::ReservedGroupName { name, .. } if name == "default"),
            "expected ReservedGroupName {{ name: \"default\", .. }}; got {err:?}"
        );
    }

    #[test]
    fn from_toml_str_accepts_same_name_across_groups() {
        // Same name in [tools] AND [group.ci] is now allowed at the schema
        // layer. The runtime conflict check happens at compose time via
        // `DuplicateToolAcrossSelectedGroups`, not at parse time.
        let toml_str = r#"
[tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci.tools]
cmake = "ocx.sh/cmake:3.29"
"#;
        let config = ProjectConfig::from_toml_str(toml_str)
            .expect("same binding name in [tools] and [group.ci] must parse successfully");
        assert!(config.tools.contains_key("cmake"), "cmake must be present in [tools]");
        assert!(
            config
                .groups
                .get("ci")
                .map(|g| g.tools.contains_key("cmake"))
                .unwrap_or(false),
            "cmake must be present in [group.ci]"
        );
    }

    #[test]
    fn parse_allows_same_tool_in_two_groups() {
        // Same tool name in two groups (NOT in [tools]) is allowed at the
        // schema layer. The cross-group conflict check is exec-time.
        let toml_str = r#"
[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[group.lint.tools]
shellcheck = "ocx.sh/shellcheck:0.10"
"#;
        let config =
            ProjectConfig::from_toml_str(toml_str).expect("same tool in two groups should parse at schema layer");
        assert!(config.tools.is_empty());
        assert_eq!(config.groups.len(), 2);
    }

    #[test]
    fn parse_accepts_full_identifier_forms() {
        // Cover all four canonical PackageRef forms accepted by
        // `PackageRef::parse`. F1: the binding name (map key) is
        // independent of the repository path.
        //
        // Every value here carries an explicit tag, digest, or both, so
        // `parse_tool_map` does not inject the bare-identifier `:latest`
        // default — see `parse_defaults_bare_identifier_to_latest_tag`
        // for the bare-repo case. Each value round-trips through
        // `PackageRef::Display` verbatim.
        let toml_str = r#"
[tools]
cmake = "ocx.sh/cmake:3.28"
mytool = "ghcr.io/acme/mytool:1.0"
pinned = "ghcr.io/acme/tool@sha256:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
digest_and_tag = "ghcr.io/acme/tool:v1@sha256:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("full identifier forms parse");
        let cases = &[
            ("cmake", "ocx.sh/cmake:3.28"),
            ("mytool", "ghcr.io/acme/mytool:1.0"),
            (
                "pinned",
                "ghcr.io/acme/tool@sha256:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
            ),
            (
                "digest_and_tag",
                "ghcr.io/acme/tool:v1@sha256:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
            ),
        ];
        for (binding, expected) in cases {
            let id = config
                .tools
                .get(*binding)
                .unwrap_or_else(|| panic!("binding {binding} present"));
            assert_eq!(
                id.to_string(),
                *expected,
                "binding {binding} must round-trip Display verbatim",
            );
        }
    }

    #[test]
    fn parse_defaults_bare_identifier_to_latest_tag() {
        // Unit 3 contract: `[tools]` and `[group.*]` entries with a registry
        // and repository but no tag and no digest get `:latest` injected at
        // parse time. The default lives at the project-config boundary, not
        // on `PackageRef` — `PackageRef::tag()` still returns `None` for
        // CLI args without a tag.
        let toml_str = r#"
[tools]
cmake = "ocx.sh/cmake"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("bare repo entries parse");

        let cmake = config.tools.get("cmake").expect("cmake binding present");
        assert_eq!(
            cmake.tag(),
            Some("latest"),
            "bare [tools] entry must default to ':latest'",
        );
        assert_eq!(cmake.to_string(), "ocx.sh/cmake:latest");

        let shellcheck = config
            .groups
            .get("ci")
            .and_then(|g| g.tools.get("shellcheck"))
            .expect("ci/shellcheck binding present");
        assert_eq!(
            shellcheck.tag(),
            Some("latest"),
            "bare [group.*] entry must default to ':latest'",
        );
        assert_eq!(shellcheck.to_string(), "ocx.sh/shellcheck:latest");
    }

    #[test]
    fn parse_preserves_tag_and_digest_identifier() {
        // Counter-case: explicit tag + digest is the most-pinned form. The
        // bare-identifier guard inspects both fields; an explicit tag must
        // suppress the `:latest` default even when the digest is also set.
        let hex = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let toml_str = format!(
            r#"[tools]
both = "ghcr.io/acme/tool:v1@sha256:{hex}"
"#
        );
        let config = ProjectConfig::from_toml_str(&toml_str).expect("tag+digest entry parses");
        let both = config.tools.get("both").expect("both binding present");
        assert_eq!(both.tag(), Some("v1"), "explicit tag preserved alongside digest");
        assert!(both.digest().is_some(), "digest preserved");
    }

    #[test]
    fn parse_preserves_digest_only_identifier_without_injecting_latest() {
        // Counter-case: digest-pinned entry has no tag, but the digest is
        // canonical pin — auto-injecting `:latest` would silently override a
        // deliberate immutable reference.
        let hex = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let toml_str = format!(
            r#"[tools]
pinned = "ghcr.io/acme/tool@sha256:{hex}"
"#
        );
        let config = ProjectConfig::from_toml_str(&toml_str).expect("digest-only entry parses");
        let pinned = config.tools.get("pinned").expect("pinned binding present");
        assert_eq!(pinned.tag(), None, "digest-only entry must not get a default tag");
        assert!(pinned.digest().is_some(), "digest preserved");
    }

    #[test]
    fn parse_preserves_explicit_tag() {
        // Counter-case: explicit tag is preserved verbatim — no normalization,
        // no override.
        let toml_str = r#"
[tools]
cmake = "ocx.sh/cmake:3.28"
"#;
        let config = ProjectConfig::from_toml_str(toml_str).expect("tagged entry parses");
        let cmake = config.tools.get("cmake").expect("cmake binding present");
        assert_eq!(cmake.tag(), Some("3.28"), "explicit tag preserved");
    }

    #[test]
    fn parse_rejects_bare_tag_value_with_missing_registry_diagnostic() {
        // F1 contract: bare-tag values (no explicit registry) are
        // rejected. The diagnostic must carry both the binding name
        // and the offending value so the user can locate the line.
        let toml = r#"[tools]
cmake = "3.28"
"#;
        let err = ProjectConfig::from_toml_str(toml).expect_err("bare tag must be rejected");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        let ProjectErrorKind::ToolValueMissingRegistry { name, value } = &pe.kind else {
            panic!("expected ToolValueMissingRegistry, got {:?}", pe.kind);
        };
        assert_eq!(name, "cmake");
        assert_eq!(value, "3.28");
    }

    #[test]
    fn parse_rejects_bare_tag_value_in_group_with_missing_registry_diagnostic() {
        // Same F1 contract applies inside `[group.*.tools]` tables — the
        // first pass walks both maps and validates uniformly.
        let toml = r#"[group.ci.tools]
shellcheck = "0.10"
"#;
        let err = ProjectConfig::from_toml_str(toml).expect_err("bare tag must be rejected in groups");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        let ProjectErrorKind::ToolValueMissingRegistry { name, value } = &pe.kind else {
            panic!("expected ToolValueMissingRegistry, got {:?}", pe.kind);
        };
        assert_eq!(name, "shellcheck");
        assert_eq!(value, "0.10");
    }

    #[test]
    fn display_chain_for_missing_registry_is_load_bearing() {
        // Message shape IS the contract here: users see this and need
        // to know which binding failed, why, and how to fix it.
        let toml = r#"[tools]
cmake = "3.28"
"#;
        let err = ProjectConfig::from_toml_str(toml).expect_err("rejected");
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("binding 'cmake'"),
            "diagnostic must name the binding: {rendered}"
        );
        assert!(
            rendered.contains("missing a registry"),
            "diagnostic must explain the failure: {rendered}"
        );
        assert!(
            rendered.contains("ocx.sh/cmake:3.28") || rendered.contains("registry/repo:tag"),
            "diagnostic must include an example: {rendered}"
        );
    }

    #[test]
    fn parse_rejects_malformed_identifier_with_tool_value_invalid() {
        // Invalid characters (uppercase repo) — `PackageRef::parse`
        // rejects with a non-MissingRegistry kind. The two-pass parser
        // must surface this as `ToolValueInvalid` so the underlying
        // `IdentifierError` reaches the diagnostic chain via `#[source]`.
        let toml = r#"[tools]
bad = "ocx.sh/CMAKE:3.28"
"#;
        let err = ProjectConfig::from_toml_str(toml).expect_err("malformed identifier rejected");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        let ProjectErrorKind::ToolValueInvalid { name, value, .. } = &pe.kind else {
            panic!("expected ToolValueInvalid, got {:?}", pe.kind);
        };
        assert_eq!(name, "bad");
        assert_eq!(value, "ocx.sh/CMAKE:3.28");
    }

    #[test]
    fn display_chain_for_reserved_group_is_load_bearing() {
        // One case where message shape IS the contract: users see this
        // and need to know what to rename. Uses `{:#}` to render the
        // full message.
        let toml_str = "[group.default]\nfoo = \"ocx.sh/foo:1\"\n";
        let err = ProjectConfig::from_toml_str(toml_str).expect_err("reserved must reject");
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("[group.default] is reserved"),
            "chain display should name the reserved-group error, got: {rendered}"
        );
    }

    #[tokio::test]
    async fn load_rejects_oversized_file() {
        // Size-cap contract: `ocx.toml` larger than 64 KiB is a sanity
        // failure, surfaced as a structured `FileTooLarge` error rather
        // than proceeding into a pathological TOML parse. Matches the
        // ambient config loader's cap and the `ocx.lock` guard in the
        // sibling module.
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("ocx.toml");

        let padding: String = "# padding comment line to exceed the size cap\n".repeat(2200);
        let oversized = format!("{padding}\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n");
        assert!(
            oversized.len() > 64 * 1024,
            "fixture must exceed 64 KiB cap, got {}",
            oversized.len()
        );
        tokio::fs::write(&path, &oversized).await.expect("write oversized");

        let err = ProjectConfig::from_path(&path)
            .await
            .expect_err("oversized config must reject");
        assert_kind!(err, ProjectErrorKind::FileTooLarge { .. });
    }

    /// A checked-in `ocx.toml` cannot declare the trust-sensitive `OCX_*`
    /// variables — not in `[env]`, not in a group's — because both sit in the
    /// namespace `ocx_env::is_reserved_ocx_key` reserves.
    ///
    /// `OCX_NO_VERIFY` turns off the policy-gated auto-verify on install/pull
    /// and is forwarded to every child ocx; `OCX_IDENTITY_TOKEN` is a bearer
    /// credential. Either one declarable from a project file would let a
    /// repository silently disable signature verification for everyone who runs
    /// a tool out of it.
    ///
    /// Built from the registry's declarations rather than string literals: the gate
    /// matches on the `OCX_` prefix, so respelling either variable outside that
    /// prefix moves it out of the gate's reach without touching the gate. That
    /// is the failure this test exists to catch, alongside the gate itself
    /// being weakened.
    #[test]
    fn project_env_cannot_declare_trust_sensitive_ocx_keys() {
        for key in [
            ocx_env::OCX_NO_VERIFY.name,
            ocx_env::OCX_IDENTITY_TOKEN.declaration().name,
        ] {
            for scope in ["env", "group.ci.env"] {
                let toml_str = format!("[{scope}]\n{key} = \"1\"\n");
                let Err(err) = ProjectConfig::from_toml_str(&toml_str) else {
                    panic!("[{scope}] must reject the reserved key {key}");
                };

                #[allow(irrefutable_let_patterns)]
                let crate::Error::Project(project_error) = err else {
                    panic!("expected Error::Project");
                };
                let ProjectErrorKind::EnvReservedKey {
                    scope: reported_scope,
                    key: reported_key,
                } = &project_error.kind
                else {
                    panic!("expected EnvReservedKey, got {:?}", project_error.kind);
                };
                assert_eq!(reported_scope, scope, "the error must name the table to edit");
                assert_eq!(reported_key, key);
            }
        }
    }

    // ── resolve() contract tests ─────────────────────────────────────────────
    //
    // Each test acquires `ocx_env::overrides::lock()` and clears the three env
    // vars that influence resolution so tests do not bleed state.
    // `OCX_CEILING_PATH` is set to the workspace root in CWD-walk tests so
    // the walk cannot escape into the real filesystem.
    //
    // W2-P3 (adr_global_toolchain_tier.md §Decision 1): the implicit
    // `$OCX_HOME/ocx.toml` home-tier fallback was removed. The home-fallback
    // tests (`resolve_walk_miss_falls_back_to_home`, `resolve_explicit_beats_home`,
    // `resolve_no_project_kill_switch_returns_none_even_with_home`,
    // `resolve_walk_hit_beats_home`, the home-tier half of
    // `resolve_lock_path_is_with_extension_lock`, `resolve_home_follows_symlinks`,
    // `resolve_home_directory_returns_none`) were deleted with the behaviour
    // they pinned. The surviving non-home tests below are updated to the new
    // 4-arg `resolve(cwd, explicit, ocx_home, global)` signature.

    /// CWD walk finds `ocx.toml` → returns `(config_path, lock_path)`.
    #[tokio::test]
    async fn resolve_walk_hit_returns_project_paths() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_NO_PROJECT);
        env.remove(&ocx_env::OCX_PROJECT);
        let tmp = tempfile::tempdir().expect("tempdir");
        env.set(&ocx_env::OCX_CEILING_PATH, tmp.path().to_str().unwrap());
        let config_path = tmp.path().join("ocx.toml");
        tokio::fs::write(&config_path, "").await.expect("write");
        let result = ProjectConfig::resolve(Some(tmp.path()), None, None, false)
            .await
            .expect("resolve ok");
        let (cp, lp) = result.expect("Some expected");
        assert_eq!(cp, config_path);
        assert_eq!(lp, tmp.path().join("ocx.lock"));
    }

    /// W2-P3 (adr_global_toolchain_tier.md §Decision 1): regression for the
    /// deleted home fallback. With no explicit `--project`, no `OCX_PROJECT`,
    /// no `global`, and a CWD-walk miss, `resolve` returns `None` even when an
    /// `$OCX_HOME/ocx.toml` exists — there is no implicit home discovery. The
    /// `ocx_home` argument names a dir that DOES contain an `ocx.toml`, so a
    /// regression that re-adds the fallback would make this `Some` and fail.
    #[tokio::test]
    async fn project_path_returns_none_without_global_or_project() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_NO_PROJECT);
        env.remove(&ocx_env::OCX_PROJECT);
        let workspace = tempfile::tempdir().expect("workspace tempdir");
        let home_dir = tempfile::tempdir().expect("home tempdir");
        env.set(&ocx_env::OCX_CEILING_PATH, workspace.path().to_str().unwrap());
        // A home `ocx.toml` exists but must NOT be discovered implicitly.
        tokio::fs::write(home_dir.path().join("ocx.toml"), "")
            .await
            .expect("write home ocx.toml");
        let result = ProjectConfig::resolve(Some(workspace.path()), None, Some(home_dir.path()), false)
            .await
            .expect("resolve ok");
        assert!(
            result.is_none(),
            "walk-miss with no --global/--project must be None — no implicit \
             $OCX_HOME/ocx.toml fallback (adr_global_toolchain_tier.md §Decision 1)"
        );
    }

    /// W2-P3 (adr_global_toolchain_tier.md §Decision 1/2): `global = true`
    /// selects `<ocx_home>/ocx.toml` directly with its sibling
    /// `<ocx_home>/ocx.lock`, bypassing the CWD walk entirely (peer to the
    /// explicit `--project` branch). A project `ocx.toml` placed in the CWD
    /// must be ignored under `global` — the global selector never consults the
    /// walk.
    #[tokio::test]
    async fn resolve_selects_ocx_home_under_global() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_NO_PROJECT);
        env.remove(&ocx_env::OCX_PROJECT);
        let ocx_home = tempfile::tempdir().expect("ocx_home tempdir");
        let workspace = tempfile::tempdir().expect("workspace tempdir");
        env.set(&ocx_env::OCX_CEILING_PATH, workspace.path().to_str().unwrap());
        // A competing project file in the CWD must be bypassed by `global`.
        tokio::fs::write(workspace.path().join("ocx.toml"), "")
            .await
            .expect("write cwd ocx.toml");

        let result = ProjectConfig::resolve(Some(workspace.path()), None, Some(ocx_home.path()), true)
            .await
            .expect("resolve ok");
        let (cp, lp) = result.expect("Some expected under --global");
        assert_eq!(
            cp,
            ocx_home.path().join("ocx.toml"),
            "--global must select <ocx_home>/ocx.toml, not the CWD project file"
        );
        assert_eq!(
            lp,
            ocx_home.path().join("ocx.lock"),
            "--global lock must be <ocx_home>/ocx.lock"
        );
    }

    /// Explicit missing path → `Err(FileNotFound)` propagated from Phase 1.
    #[tokio::test]
    async fn resolve_explicit_missing_returns_file_not_found_error() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_NO_PROJECT);
        env.remove(&ocx_env::OCX_PROJECT);
        env.remove(&ocx_env::OCX_CEILING_PATH);
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.toml");
        let err = ProjectConfig::resolve(None, Some(&missing), None, false)
            .await
            .expect_err("missing explicit path must be FileNotFound");
        assert!(
            matches!(
                err,
                ocx_config::error::Error::FileNotFound {
                    path: ref p,
                    tier: ocx_config::error::ConfigSource::Project,
                } if *p == missing,
            ),
            "expected FileNotFound(Project) for missing explicit path, got: {err:?}"
        );
    }

    // ── reserved `all` group name ────────────────────────────────────────

    /// Plan §Phase 3.1: `parse_rejects_reserved_all_group`
    ///
    /// `[group.all]` must be rejected at parse time with
    /// `ReservedGroupName { name: "all", .. }`.
    #[test]
    fn parse_rejects_reserved_all_group() {
        let toml_str = r#"
[group.all]
foo = "ocx.sh/foo:1"
"#;
        let err = ProjectConfig::from_toml_str(toml_str).expect_err("[group.all] must reject");
        let crate::Error::Project(ref pe) = err else {
            panic!("expected a project-tier error, got {err:?}");
        };
        assert!(
            matches!(&pe.kind, ProjectErrorKind::ReservedGroupName { name, .. } if name == "all"),
            "expected ReservedGroupName {{ name: \"all\", .. }}; got {err:?}"
        );
    }

    /// Plan §Phase 3.1: `display_chain_for_reserved_all_is_load_bearing`
    ///
    /// The formatted error for `[group.all]` must contain the load-bearing
    /// substrings `"[group.all] is reserved"` and `"reserved keyword"`.
    #[test]
    fn display_chain_for_reserved_all_is_load_bearing() {
        use crate::ProjectErrorKind;
        use crate::error::ProjectError;
        let kind = ProjectErrorKind::ReservedGroupName {
            name: "all".into(),
            hint: "rename this group; `all` is a reserved keyword that selects every declared group",
        };
        let err = crate::Error::from(ProjectError::new(std::path::PathBuf::new(), kind));
        let formatted = format!("{err:#}");
        assert!(
            formatted.contains("[group.all] is reserved"),
            "formatted error must contain '[group.all] is reserved'; got: {formatted:?}"
        );
        assert!(
            formatted.contains("reserved keyword"),
            "formatted error must contain 'reserved keyword'; got: {formatted:?}"
        );
    }

    // ── C-005 / C-006: lazy-mode + lazy-report at the three config tiers ────

    /// `lazy-mode` parses at the toolchain (top-level scalar), `[group.<g>]`
    /// and `[package."<id>"]` tiers, and each declaration lands in its own
    /// struct field. Three tiers in one file so a parser that routed one
    /// tier's value into another's field cannot pass.
    #[test]
    fn lazy_mode_parses_at_toolchain_group_and_package_tiers() {
        let toml = r#"lazy-mode = "never"

[tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci]
lazy-mode = "always"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[package."ghcr.io/acme/cli:v1"]
lazy-mode = "always"
"#;
        let config = ProjectConfig::from_toml_str(toml).expect("lazy-mode parses at all three tiers");
        assert_eq!(config.lazy_mode, Some(LazyMode::Never), "toolchain tier");
        let group = config.groups.get("ci").expect("group 'ci' present");
        assert_eq!(group.lazy_mode, Some(LazyMode::Always), "group tier");
        assert_eq!(
            group.tools.get("shellcheck").map(ToString::to_string),
            Some("ocx.sh/shellcheck:0.10".to_string()),
            "a group carrying lazy-mode still parses its tools sub-table"
        );
        assert_eq!(
            config
                .packages
                .get("ghcr.io/acme/cli:v1")
                .expect("package entry present")
                .lazy_mode,
            Some(LazyMode::Always),
            "package tier"
        );
    }

    /// The `lazy-report` mirror of the above, one tier shorter: there is no
    /// `[group.<g>].lazy-report`.
    #[test]
    fn lazy_report_parses_at_toolchain_and_package_tiers() {
        let toml = r#"lazy-report = "silent"

[tools]
cmake = "ocx.sh/cmake:3.28"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
lazy-report = "progress"
"#;
        let config = ProjectConfig::from_toml_str(toml).expect("lazy-report parses at both its tiers");
        assert_eq!(config.lazy_report, Some(LazyReport::Silent), "toolchain tier");
        let settings = config
            .packages
            .get("ghcr.io/acme/cli:v1")
            .expect("package entry present");
        assert_eq!(settings.lazy_report, Some(LazyReport::Progress), "package tier");
        assert!(settings.no_patches, "the pre-existing package setting still parses");
    }

    /// `[group.<g>].lazy-report` is **not** a key — it is rejected, not
    /// ignored.
    ///
    /// The shim process that resolves `lazy-report` never learns which group
    /// composed the tool, so a group-tier value could only ever be written and
    /// never read. Accepting and dropping it is exactly the settable-and-
    /// unreadable defect the removal exists to close, so the parser has to
    /// say so. `lazy-mode` in the same table is the positive control: it is
    /// still a group-tier key, so the rejection below cannot come from a
    /// parser that stopped accepting scalars in `[group.<g>]` altogether.
    #[test]
    fn group_tier_lazy_report_is_rejected_while_lazy_mode_is_accepted() {
        let accepted = ProjectConfig::from_toml_str("[group.ci]\nlazy-mode = \"always\"\n")
            .expect("[group.<g>].lazy-mode is still a recognized key");
        assert_eq!(
            accepted.groups.get("ci").expect("group 'ci' present").lazy_mode,
            Some(LazyMode::Always)
        );

        let error = ProjectConfig::from_toml_str("[group.ci]\nlazy-report = \"progress\"\n")
            .expect_err("[group.<g>].lazy-report must be refused, never silently ignored");
        let rendered = error.to_string();
        assert!(
            rendered.contains("lazy-report"),
            "the diagnostic must name the offending key; got {rendered}"
        );
    }

    /// C-006: an undeclared tier is `None` — "inherit", never
    /// [`LazyMode::Never`]. A `#[serde(default)]` that resolved to a floor
    /// value at parse time would make every config file an explicit `never`
    /// declaration and strand the tiers below it.
    #[test]
    fn absent_lazy_settings_leave_every_tier_none() {
        let toml = r#"[tools]
cmake = "ocx.sh/cmake:3.28"

[group.ci.tools]
shellcheck = "ocx.sh/shellcheck:0.10"

[package."ghcr.io/acme/cli:v1"]
no-patches = true
"#;
        let config = ProjectConfig::from_toml_str(toml).expect("parse");
        assert_eq!(config.lazy_mode, None);
        assert_eq!(config.lazy_report, None);
        let group = config.groups.get("ci").expect("group 'ci' present");
        assert_eq!(group.lazy_mode, None);
        let settings = config.packages.get("ghcr.io/acme/cli:v1").expect("package entry");
        assert_eq!(settings.lazy_mode, None);
        assert_eq!(settings.lazy_report, None);
    }

    /// C-005: an unrecognized wire value is a parse error at every tier, not a
    /// silent default.
    #[test]
    fn lazy_mode_unknown_value_rejected_at_every_tier() {
        let cases = [
            ("toolchain", "lazy-mode = \"sometimes\"\n".to_string()),
            ("group", "[group.ci]\nlazy-mode = \"sometimes\"\n".to_string()),
            (
                "package",
                "[package.\"ghcr.io/acme/cli:v1\"]\nlazy-mode = \"sometimes\"\n".to_string(),
            ),
        ];
        for (tier, toml) in cases {
            let err = ProjectConfig::from_toml_str(&toml)
                .err()
                .unwrap_or_else(|| panic!("`sometimes` must be rejected at the {tier} tier"));
            assert_kind!(err, ProjectErrorKind::TomlParse(_));
        }
    }

    /// The `lazy-report` mirror: an unrecognized value is rejected at both of
    /// its tiers. No group row — the key does not exist there, and its
    /// rejection is `group_tier_lazy_report_is_rejected_while_lazy_mode_is_accepted`'s
    /// subject rather than this test's.
    #[test]
    fn lazy_report_unknown_value_rejected_at_every_tier() {
        let cases = [
            ("toolchain", "lazy-report = \"loud\"\n".to_string()),
            (
                "package",
                "[package.\"ghcr.io/acme/cli:v1\"]\nlazy-report = \"loud\"\n".to_string(),
            ),
        ];
        for (tier, toml) in cases {
            let err = ProjectConfig::from_toml_str(&toml)
                .err()
                .unwrap_or_else(|| panic!("`loud` must be rejected at the {tier} tier"));
            assert_kind!(err, ProjectErrorKind::TomlParse(_));
        }
    }

    /// Admitting two new scalar keys must not have loosened
    /// `deny_unknown_fields`: a typo beside a valid `lazy-mode` is still a
    /// parse error at the toolchain and package tiers.
    #[test]
    fn unknown_key_beside_lazy_mode_still_rejected() {
        let toolchain = r#"lazy-mode = "always"
lazy-mod = "always"
"#;
        let err = ProjectConfig::from_toml_str(toolchain).expect_err("unknown top-level key must reject");
        assert_kind!(err, ProjectErrorKind::TomlParse(_));

        let package = r#"[package."ghcr.io/acme/cli:v1"]
lazy-mode = "always"
bogus = true
"#;
        let err = ProjectConfig::from_toml_str(package).expect_err("unknown [package] key must reject");
        assert_kind!(err, ProjectErrorKind::TomlParse(_));
    }

    /// The group tier's equivalent. `parse_group` walks the table by hand, so
    /// its unknown-key rejection is separate code from the two
    /// `deny_unknown_fields` derives above and needs its own proof.
    ///
    /// A non-string value is used deliberately: a *string*-valued unknown key
    /// takes the `GroupHoldsDirectBinding` arm (any string under an
    /// unrecognized key is the removed flat binding form), which is the
    /// pre-existing contract pinned by
    /// [`group_direct_binding_under_subtable_key_still_reports_flat_form`].
    #[test]
    fn unknown_non_string_key_beside_lazy_mode_in_group_still_rejected() {
        let toml = r#"[group.ci]
lazy-mode = "always"
bogus = 1
"#;
        let err = ProjectConfig::from_toml_str(toml).expect_err("unknown [group.ci] key must reject");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        let ProjectErrorKind::UnknownGroupSection { group, key } = &pe.kind else {
            panic!("expected UnknownGroupSection, got {:?}", pe.kind);
        };
        assert_eq!(group, "ci");
        assert_eq!(key, "bogus");
    }

    // ── C-012–C-015 / S-012: the toolchain name grammar and the two
    //    activation keys (plan_toolchain_activation.md, ADR item 17) ────────
    //
    // Written from the plan's contracts and the ADR, never from the
    // validator's body. While `validate_toolchain_name` is `unimplemented!()`,
    // every case below that reaches it reports a PANIC rather than a variant
    // mismatch — that panic is the Specify-stage red. The cases that do not
    // reach it (an earlier gate returns first) say so at their own site, so
    // nobody reads their green as evidence the validator works.

    /// Refuse `toml`, returning the structured error together with the exit
    /// code the CLI derives from it.
    ///
    /// Variant and exit code travel together at every call site below: a
    /// perfectly correct message, and a test asserting only the variant stays
    /// green straight through it.
    fn refuse_ocx_toml(toml: &str) -> crate::error::ProjectError {
        let err = ProjectConfig::from_toml_str(toml).expect_err("this ocx.toml must be refused");
        #[allow(irrefutable_let_patterns)]
        let crate::Error::Project(pe) = err else {
            panic!("expected Error::Project");
        };
        *pe
    }

    /// The error [`validate_toolchain_name`] produces for `name` at `scope`,
    /// or `None` when the name is admitted.
    ///
    /// The charset table calls the validator directly rather than routing
    /// through TOML, because several of its rows are names TOML itself
    /// re-interprets before the validator could ever see them — see
    /// [`c014_a_bare_dotted_tools_key_is_toml_nesting_and_never_reaches_the_validator`].
    /// The three call sites are proved separately, by
    /// [`c014_the_charset_fires_at_all_three_declaration_sites`].
    fn validate_name(scope: &str, name: &str) -> Option<ProjectErrorKind> {
        match validate_toolchain_name(scope, name, std::path::Path::new("ocx.toml")) {
            Ok(()) => None,
            Err(err) => {
                #[allow(irrefutable_let_patterns)]
                let crate::Error::Project(pe) = err else {
                    panic!("expected Error::Project");
                };
                Some(pe.kind)
            }
        }
    }

    // ── C-014: the charset ──────────────────────────────────────────────────

    /// C-014 (E2, E3, E8, E9, E12, E14, E15): the grammar admits every name
    /// shape projects already write — one character, all digits, an interior
    /// dot, a TRAILING dot, an interior `..`, uppercase, and exactly the
    /// 64-byte cap.
    ///
    /// `MSBuild` and `python3.13` are the ADR's own reason `SLUG_PATTERN_STR`
    /// is deliberately not reused (it is lowercase-only and forbids `.`).
    /// `foo.` and `a..b` are admitted on purpose: the tail class admits `.`,
    /// and a `..` *substring* is not a path component. `..` alone is the
    /// component the ADR names and is refused by the head class, below.
    #[test]
    fn c014_charset_admits_the_names_projects_already_write() {
        let at_cap = "a".repeat(SLUG_MAX_LEN);
        for name in [
            "a",
            "13",
            "python3.13",
            "MSBuild",
            "go-task",
            "rust-essentials",
            "foo.",
            "a..b",
            at_cap.as_str(),
        ] {
            assert!(
                validate_name("tools", name).is_none(),
                "C-014 must admit {name:?}: narrowing the charset breaks existing projects for a \
                 reason unrelated to the injection the validator exists to close"
            );
        }
    }

    /// C-014 / item 17 (E1): the empty name is refused.
    ///
    /// `"" = "ocx.sh/x:1"` is a legal TOML key (verified), so this is a file a
    /// user can actually write. Unrefused it renders as the group directory
    /// itself rather than as an entry inside it. Asserted at the validator and
    /// again through the parser, because the head class is the only thing that
    /// makes the empty string illegal — there is no separate length floor.
    #[test]
    fn c014_charset_refuses_an_empty_name() {
        let Some(kind) = validate_name("tools", "") else {
            panic!("C-014 must refuse the empty name");
        };
        assert!(
            matches!(&kind, ProjectErrorKind::InvalidToolchainNameCharset { scope, name }
                if scope == "tools" && name.is_empty()),
            "expected InvalidToolchainNameCharset {{ scope: \"tools\", name: \"\" }}; got {kind:?}"
        );

        let pe = refuse_ocx_toml("[tools]\n\"\" = \"ocx.sh/x:1\"\n");
        assert!(
            matches!(&pe.kind, ProjectErrorKind::InvalidToolchainNameCharset { .. }),
            "an empty [tools] key must reach the charset refusal; got {:?}",
            pe.kind
        );
    }

    /// C-014 (E3, E4): `SLUG_MAX_LEN` is an INCLUSIVE cap — 64 bytes is
    /// admitted, 65 is refused.
    ///
    /// One test for both sides so the off-by-one is visible at the assertion
    /// site: a `>=` where `>` belongs refuses `at_cap` and passes any test that
    /// only checked the over-long case.
    #[test]
    fn c014_charset_admits_exactly_64_bytes_and_refuses_65() {
        let at_cap = "a".repeat(SLUG_MAX_LEN);
        let over_cap = "a".repeat(SLUG_MAX_LEN + 1);
        assert_eq!(at_cap.len(), 64, "fixture must sit exactly on the cap");
        assert_eq!(over_cap.len(), 65, "fixture must sit exactly one byte past the cap");

        assert!(
            validate_name("tools", &at_cap).is_none(),
            "the cap is inclusive: {SLUG_MAX_LEN} bytes is admitted"
        );
        let Some(kind) = validate_name("tools", &over_cap) else {
            panic!("a {}-byte name must be refused", over_cap.len());
        };
        assert!(
            matches!(&kind, ProjectErrorKind::InvalidToolchainNameCharset { name, .. } if name == &over_cap),
            "expected InvalidToolchainNameCharset echoing the over-long name; got {kind:?}"
        );
    }

    /// C-014 (E5, E6, E7, E10, E11): the head class is `[A-Za-z0-9]`, so a
    /// leading `-`, `.` or `_` is refused — and with it `.` and `..`, the two
    /// traversal spellings the ADR names as the reason the head class is
    /// narrower than the tail class.
    #[test]
    fn c014_charset_refuses_a_leading_dash_dot_or_underscore() {
        for name in ["-foo", ".foo", "_foo", "..", ".", "-", "_"] {
            let Some(kind) = validate_name("tools", name) else {
                panic!("C-014 must refuse {name:?}: the head class admits only [A-Za-z0-9]");
            };
            assert!(
                matches!(&kind, ProjectErrorKind::InvalidToolchainNameCharset { name: got, .. } if got == name),
                "expected InvalidToolchainNameCharset echoing {name:?}; got {kind:?}"
            );
        }
    }

    /// C-014 (E16): 64 `é` is 64 *characters* and 128 *bytes*, and is refused.
    ///
    /// The grammar is an ASCII charset and the cap is a BYTE cap. A validator
    /// counting `chars()` against `SLUG_MAX_LEN` admits this name and then
    /// renders a 128-byte path component; a validator that folded to Unicode
    /// alphanumerics — the mistake `mutate.rs::validate_group_name` already
    /// makes — admits it too.
    #[test]
    fn c014_charset_refuses_non_ascii_even_inside_the_64_character_count() {
        let accented = "é".repeat(64);
        assert_eq!(accented.chars().count(), 64, "fixture is 64 characters");
        assert_eq!(accented.len(), 128, "fixture is 128 bytes");
        let Some(kind) = validate_name("tools", &accented) else {
            panic!("C-014 must refuse a non-ASCII name");
        };
        let ProjectErrorKind::InvalidToolchainNameCharset { name, .. } = &kind else {
            panic!("expected InvalidToolchainNameCharset; got {kind:?}");
        };
        assert_eq!(name, &accented, "the diagnostic must quote the offending name");
    }

    /// C-014 (E17–E20) — the security half of the contract. Both a `[tools]`
    /// key and a `[group.<g>]` name become path components of the rendered
    /// tree, and in following mode `ocx env` emits those paths as environment
    /// values.
    ///
    /// The two newline rows are the discriminating ones. Rust's `regex`
    /// anchors `$` to the end of the haystack rather than to the position
    /// before a trailing `\n` as PCRE does — an implementation that ports a
    /// PCRE habit, or that checks only the first line, admits `abc\n`. Both
    /// the interior and the TRAILING spelling are asserted so that mistake has
    /// a reachable red whichever implementation shape is chosen.
    #[test]
    fn c014_charset_refuses_a_separator_space_control_byte_or_nul() {
        for name in [
            "a b", "a/b", "a\\b", "a:b", "a\nb", "abc\n", "a\tb", "a\u{0}b", "a\u{7f}b",
        ] {
            let Some(kind) = validate_name("tools", name) else {
                panic!("C-014 must refuse {name:?}: it escapes the home the containment policy defends");
            };
            assert!(
                matches!(&kind, ProjectErrorKind::InvalidToolchainNameCharset { .. }),
                "expected InvalidToolchainNameCharset for {name:?}; got {kind:?}"
            );
        }
    }

    /// C-014 (E13) — the trap. A BARE `python3.13 = "ocx.sh/py:1"` never
    /// reaches the validator: TOML reads a bare dotted key as nesting, so the
    /// value deserialises as `{tools: {python3: {13: …}}}` and
    /// `RawProjectConfig.tools: BTreeMap<String, String>` refuses a table
    /// value on the FIRST pass.
    ///
    /// Its quoted twin `"python3.13"` is the only spelling that reaches C-014,
    /// and it is admitted (E14) — the ADR's own motivating example. Both halves
    /// are asserted here so a reader does not conclude from the refusal that
    /// dots are illegal.
    #[test]
    fn c014_a_bare_dotted_tools_key_is_toml_nesting_and_never_reaches_the_validator() {
        let pe = refuse_ocx_toml("[tools]\npython3.13 = \"ocx.sh/py:1\"\n");
        assert!(
            matches!(&pe.kind, ProjectErrorKind::TomlParse(_)),
            "a bare dotted key is a TOML shape fault, not a charset fault; got {:?}",
            pe.kind
        );

        let config = ProjectConfig::from_toml_str("[tools]\n\"python3.13\" = \"ocx.sh/py:1\"\n")
            .expect("the quoted spelling is the ADR's own motivating example and must parse");
        assert!(
            config.tools.contains_key("python3.13"),
            "the quoted key must land verbatim; got {:?}",
            config.tools.keys().collect::<Vec<_>>()
        );
    }

    /// C-014 / item 17: the validator fires at ALL THREE declaration sites,
    /// and each refusal names its own scope.
    ///
    /// One validator, three call sites, is the contract — so a wiring that
    /// covered only `[tools]` would leave a group name unchecked, and a group
    /// name is a path component exactly as a tool name is.
    #[test]
    fn c014_the_charset_fires_at_all_three_declaration_sites() {
        let cases = [
            ("tools", "[tools]\n\"a b\" = \"ocx.sh/x:1\"\n"),
            ("group", "[group.\"a b\"]\n"),
            ("group.ci.tools", "[group.ci.tools]\n\"a b\" = \"ocx.sh/x:1\"\n"),
        ];
        for (expected_scope, toml) in cases {
            let pe = refuse_ocx_toml(toml);
            let ProjectErrorKind::InvalidToolchainNameCharset { scope, name } = &pe.kind else {
                panic!(
                    "expected InvalidToolchainNameCharset at {expected_scope}; got {:?}",
                    pe.kind
                );
            };
            assert_eq!(scope, expected_scope, "the refusal must name the site it fired at");
            assert_eq!(name, "a b", "the refusal must echo the offending name");
        }
    }

    /// C-014 — the drift detector the architecture pass asked for.
    ///
    /// The user-facing message spells the grammar and the cap as LITERALS in
    /// `error.rs`, while the enforced rule lives in
    /// [`TOOLCHAIN_NAME_PATTERN_STR`] and [`SLUG_MAX_LEN`] here. Widening the
    /// grammar or bumping the cap without editing the message makes the
    /// message lie to the user, silently; nothing else notices.
    #[test]
    fn c014_the_refusal_message_quotes_the_enforced_pattern_and_cap() {
        let rendered = ProjectErrorKind::InvalidToolchainNameCharset {
            scope: "tools".to_string(),
            name: "a b".to_string(),
        }
        .to_string();
        // RUL-23: `contains` alone stayed green under a mutated pattern that
        // was a substring of the message (e.g. a widened tail class), because
        // the mutated text still contained the shorter, unmutated needle. The
        // quoted pattern is extracted from between the message's own fixed
        // wording and compared for EQUALITY, so any drift between the
        // enforced regex and the literal in `error.rs` reds here.
        let after_must_match = rendered
            .split_once("must match ")
            .map(|(_, rest)| rest)
            .unwrap_or_else(|| panic!("message must contain 'must match '; got {rendered:?}"));
        let quoted_pattern = after_must_match
            .split_once(" and be at most")
            .map(|(pattern, _)| pattern)
            .unwrap_or_else(|| panic!("message must contain ' and be at most'; got {rendered:?}"));
        assert_eq!(
            quoted_pattern, TOOLCHAIN_NAME_PATTERN_STR,
            "the message must quote the enforced pattern EXACTLY, not merely a superstring of it; got {rendered:?}"
        );
        // W-1 (round-1 review): the cap half stayed on `contains`, so a
        // mutated cap of `6` or `4` — both substrings of `64` — would have
        // stayed green. Extract the same way as the pattern and assert
        // EQUALITY against `SLUG_MAX_LEN`.
        let after_at_most = after_must_match
            .split_once(" and be at most ")
            .map(|(_, rest)| rest)
            .unwrap_or_else(|| panic!("message must contain ' and be at most '; got {rendered:?}"));
        let quoted_cap = after_at_most
            .split_once(" bytes")
            .map(|(cap, _)| cap)
            .unwrap_or_else(|| panic!("message must contain ' bytes' after the cap; got {rendered:?}"));
        assert_eq!(
            quoted_cap,
            SLUG_MAX_LEN.to_string(),
            "the message must quote the enforced cap EXACTLY, not merely a superstring of it; got {rendered:?}"
        );
    }

    /// W-2 (round-1 review): the merged `InvalidToolchainNameCharset`
    /// variant stays merged, but the message must still say which of its two
    /// causes the input actually broke — a bad character and an over-long
    /// name are different fixes, and a reader should not have to guess.
    #[test]
    fn c014_the_refusal_message_names_which_rule_the_name_broke() {
        let charset_only = ProjectErrorKind::InvalidToolchainNameCharset {
            scope: "tools".to_string(),
            name: "a b".to_string(),
        }
        .to_string();
        assert!(
            charset_only.contains("the character set is wrong") && !charset_only.contains("too long"),
            "a space breaks only the charset rule; got {charset_only:?}"
        );

        let over_cap = "a".repeat(SLUG_MAX_LEN + 1);
        let length_only = ProjectErrorKind::InvalidToolchainNameCharset {
            scope: "tools".to_string(),
            name: over_cap,
        }
        .to_string();
        assert!(
            length_only.contains("the name is too long") && !length_only.contains("character set is wrong"),
            "a 65-byte all-ASCII-alnum name breaks only the length rule; got {length_only:?}"
        );
    }

    // ── C-013 + C-015: `bin`, at every site, in every ASCII case ────────────

    /// C-013 / C-015 / item 17 (E21–E23, E26): `bin` is refused as a tool name
    /// at BOTH tool sites, in every ASCII case, and the binding it declares is
    /// present in the parsed config.
    ///
    /// The reservation held `bin` for a per-group launcher directory. The
    /// rendered tree puts every user-supplied name under `links/` (C-071), so
    /// a tool named `bin` renders at `links/<group>/bin` and collides with
    /// nothing — the refusal is deleted rather than reworded, because no rule
    /// is left for its message to describe.
    ///
    /// RED: restore the `is_reserved_toolchain_name(name, "bin")` arm in
    /// `validate_toolchain_name` and every row here exits 78.
    #[test]
    fn c073_bin_is_accepted_as_a_tool_name_at_both_tool_sites_in_every_ascii_case() {
        for spelling in ["bin", "Bin", "BIN"] {
            let config = ProjectConfig::from_toml_str(&format!("[tools]\n{spelling} = \"ocx.sh/x:1\"\n"))
                .unwrap_or_else(|e| panic!("C-073 — [tools] {spelling} must parse; got {e}"));
            assert!(
                config.tools.contains_key(spelling),
                "the binding must survive into the parsed config, not merely fail to be refused"
            );

            let config = ProjectConfig::from_toml_str(&format!("[group.ci.tools]\n{spelling} = \"ocx.sh/x:1\"\n"))
                .unwrap_or_else(|e| panic!("C-073 — [group.ci.tools] {spelling} must parse; got {e}"));
            assert!(
                config.groups["ci"].tools.contains_key(spelling),
                "the group binding must survive into the parsed config too"
            );
        }
    }

    /// C-073 / item 17 (E24, E25): `bin` is ACCEPTED as a GROUP name in every
    /// ASCII case; only `default` and `all` remain reserved, and both are CLI
    /// selectors rather than tree names.
    ///
    /// The last row is the pair the reservation used to refuse twice — a tool
    /// named `bin` inside a group named `bin`. It now parses, and both names
    /// survive into the config, which is what makes `links/bin/bin` a
    /// renderable path.
    #[test]
    fn c073_bin_is_accepted_as_a_group_name_in_every_ascii_case() {
        for spelling in ["bin", "Bin", "BIN", "bIn"] {
            let toml = format!("[group.{spelling}.tools]\ncmake = \"ocx.sh/cmake:3.28\"\n");
            let config = ProjectConfig::from_toml_str(&toml)
                .unwrap_or_else(|e| panic!("[group.{spelling}] must parse; got {e}"));
            assert!(
                config.groups[spelling].tools.contains_key("cmake"),
                "the group must survive into the parsed config under its as-written spelling"
            );
        }

        let config = ProjectConfig::from_toml_str("[group.bin.tools]\nbin = \"ocx.sh/x:1\"\n")
            .expect("C-073 — a `bin` tool inside a `bin` group must parse");
        assert!(config.groups["bin"].tools.contains_key("bin"));
    }

    /// C-013 scope (E31, E32): `default` and `all` stay legal as TOOL names.
    ///
    /// They are reserved as GROUP names only (ADR § *Reserved and validated
    /// names*). This reds the moment a folded reserved set forgets the site
    /// distinction and over-refuses a `[tools] default` that is legal today —
    /// the failure mode a single shared reserved list invites.
    #[test]
    fn c013_default_and_all_stay_legal_as_tool_names() {
        for spelling in ["default", "all", "Default", "ALL"] {
            let toml =
                format!("[tools]\n{spelling} = \"ocx.sh/x:1\"\n\n[group.ci.tools]\n{spelling} = \"ocx.sh/y:1\"\n");
            let config = ProjectConfig::from_toml_str(&toml)
                .unwrap_or_else(|e| panic!("`{spelling}` is reserved as a GROUP name only; got {e:?}"));
            assert!(
                config.tools.contains_key(spelling),
                "[tools] {spelling} must be admitted; got {:?}",
                config.tools.keys().collect::<Vec<_>>()
            );
            assert!(
                config
                    .groups
                    .get("ci")
                    .is_some_and(|group| group.tools.contains_key(spelling)),
                "[group.ci.tools] {spelling} must be admitted"
            );
        }
    }

    // ── C-015 / RUL-1: the fold reaches the shipped group reservations ──────

    /// C-015 / RUL-1 (E28–E30): `[group.default]` and `[group.all]` are
    /// refused in EVERY ASCII case, not only lowercase.
    ///
    /// `[group.Default]` silently coexisting with the `default` group derived
    /// from `[tools]` is the collision the reservation exists to stop — and a
    /// byte-exact `contains_key` lets it through. Lowercase rows are the
    /// regression control on the shipped behaviour.
    ///
    /// NOTE for the reader of a red: this case returns from the `default` /
    /// `all` guards, which sit BEFORE `validate_toolchain_name`. It therefore
    /// passes against the stub, and its red is the fold mutation, not an
    /// `unimplemented!()` panic.
    #[test]
    fn c015_the_reserved_group_keywords_are_refused_in_every_ascii_case() {
        for spelling in ["default", "Default", "DEFAULT", "dEfAuLt", "all", "All", "ALL", "aLl"] {
            let toml = format!("[group.{spelling}.tools]\ncmake = \"ocx.sh/cmake:3.28\"\n");
            let pe = refuse_ocx_toml(&toml);
            let ProjectErrorKind::ReservedGroupName { name, hint } = &pe.kind else {
                panic!("expected ReservedGroupName for [group.{spelling}]; got {:?}", pe.kind);
            };
            assert_eq!(
                name, spelling,
                "the message must echo the user's own spelling so they can find the line"
            );
            assert!(!hint.is_empty(), "the shipped per-keyword hint must survive the fold");
        }
    }

    /// C-015 / RUL-1, regression control: the two lowercase spellings keep
    /// their SHIPPED hint text, byte-unchanged.
    ///
    /// The fold widens which names are refused; it must not rewrite what the
    /// user is told. Each keyword keeps its own hint — `default` points at
    /// `[tools]`, `all` explains the expansion keyword — so a fold implemented
    /// with one shared message would red here.
    #[test]
    fn c015_the_folded_refusal_keeps_each_keywords_own_shipped_hint() {
        let default_err = refuse_ocx_toml("[group.Default]\n");
        let rendered = format!("{:#}", default_err.kind);
        assert!(
            rendered.contains("[group.Default] is reserved"),
            "the message must name the group as written; got {rendered:?}"
        );
        assert!(
            rendered.contains("put tools in the top-level [tools] table"),
            "`default` keeps its own shipped hint; got {rendered:?}"
        );

        let all_err = refuse_ocx_toml("[group.ALL]\n");
        let rendered = format!("{:#}", all_err.kind);
        assert!(
            rendered.contains("[group.ALL] is reserved"),
            "the message must name the group as written; got {rendered:?}"
        );
        assert!(
            rendered.contains("reserved keyword"),
            "`all` keeps its own shipped hint; got {rendered:?}"
        );
    }

    /// C-013 / C-014 (E33) — the ordering question, answered once so it is not
    /// re-asked.
    ///
    /// No input is both reserved and off-charset: both surviving reserved
    /// words (`default`, `all`) are charset-valid in every ASCII case, so the
    /// two checks cannot both fire on one name and "which refusal wins" is not
    /// a question BETWEEN CHECKS. It is only a question between SITES, which
    /// the two ordering tests below answer.
    ///
    /// `[group."Default "]` is the near-miss that proves it: the trailing space
    /// takes it out of the reserved set (the fold compares whole strings) and
    /// into the charset refusal.
    #[test]
    fn no_name_is_both_reserved_and_off_charset_so_the_two_refusals_cannot_race() {
        for reserved in ["default", "Default", "all", "ALL"] {
            assert!(
                !matches!(
                    validate_name("tools", reserved),
                    Some(ProjectErrorKind::InvalidToolchainNameCharset { .. })
                ),
                "{reserved:?} is charset-valid, so a charset refusal here would mean the two \
                 checks can race on one input"
            );
        }

        let pe = refuse_ocx_toml("[group.\"Default \"]\n");
        assert!(
            matches!(&pe.kind, ProjectErrorKind::InvalidToolchainNameCharset { name, .. } if name == "Default "),
            "a trailing space leaves the reserved set and lands in the charset refusal; got {:?}",
            pe.kind
        );
    }

    /// Ordering (E37): with an off-charset group and `[group.default]` in one
    /// file, the shipped `default` guard reports first — it runs before the
    /// group loop that validates names.
    ///
    /// The competing name is `"a b"`, not the former `bin`: C-073 makes
    /// `[group.bin]` legal, so a `bin` probe would leave one refusal in the
    /// file and stop testing the ordering it names.
    #[test]
    fn ordering_the_reserved_default_guard_precedes_the_group_name_validator() {
        let pe = refuse_ocx_toml("[group.\"a b\"]\n\n[group.default]\n");
        assert!(
            matches!(&pe.kind, ProjectErrorKind::ReservedGroupName { name, .. } if name == "default"),
            "the `default` guard runs before the group-name validator; got {:?}",
            pe.kind
        );
    }

    /// Ordering (E38): with an off-charset `[tools]` key and `[group.bin]` in
    /// one file, the `[tools]` refusal reports first — `parse_tool_map` runs
    /// before the group loop.
    #[test]
    fn ordering_the_tools_table_is_validated_before_any_group() {
        let pe = refuse_ocx_toml("[tools]\n\"a b\" = \"ocx.sh/x:1\"\n\n[group.\"c d\"]\n");
        let ProjectErrorKind::InvalidToolchainNameCharset { scope, name } = &pe.kind else {
            panic!("[tools] is walked before the groups; got {:?}", pe.kind);
        };
        assert_eq!(scope, "tools");
        assert_eq!(name, "a b");
    }

    // ── S-012: `ocx` and the privilege names are never refused ──────────────

    /// S-012 (E34, E35): a tool named `ocx` is ADMITTED — in every ASCII case.
    ///
    /// Asserts the admission (the binding is present in the parsed config),
    /// not merely the absence of an error: a parser that dropped the key on
    /// the floor would satisfy an `is_ok()` assertion.
    ///
    /// C-015 folds *reserved-name* comparisons, and `ocx` is not in the
    /// reserved set — so the fold must not smuggle it in. This reds the moment
    /// someone helpfully reserves `ocx`.
    #[test]
    fn s012_a_tool_named_ocx_is_admitted_in_every_ascii_case() {
        for spelling in ["ocx", "Ocx", "OCX", "oCx"] {
            let toml = format!("[tools]\n{spelling} = \"ocx.sh/ocx/cli:1\"\n");
            let config = ProjectConfig::from_toml_str(&toml)
                .unwrap_or_else(|e| panic!("S-012: `{spelling}` must never be refused; got {e:?}"));
            assert!(
                config.tools.contains_key(spelling),
                "the binding must be present as written; got {:?}",
                config.tools.keys().collect::<Vec<_>>()
            );
        }
    }

    /// S-012 (E36): the privilege names and a group named `ocx` are admitted
    /// too — a name collision is resolved at render, never by a parse refusal.
    #[test]
    fn s012_the_privilege_names_and_a_group_named_ocx_are_admitted() {
        for spelling in ["sudo", "pkexec", "doas", "Sudo"] {
            let toml = format!("[tools]\n{spelling} = \"ocx.sh/x:1\"\n");
            let config = ProjectConfig::from_toml_str(&toml)
                .unwrap_or_else(|e| panic!("S-012: `{spelling}` must never be refused; got {e:?}"));
            assert!(config.tools.contains_key(spelling), "the binding must be present");
        }

        let config = ProjectConfig::from_toml_str("[group.ocx.tools]\ncmake = \"ocx.sh/cmake:3.28\"\n")
            .expect("S-012: a group named `ocx` must never be refused");
        assert!(
            config.groups.contains_key("ocx"),
            "the group must be present; got {:?}",
            config.groups.keys().collect::<Vec<_>>()
        );
    }

    // ── C-012: `activate` and `pinned` ──────────────────────────────────────

    /// C-012 (E40): both keys absent leave both tiers `None` — "inherit",
    /// never the floor.
    ///
    /// A `#[serde(default)]` resolving to a floor value at parse time would
    /// make every existing `ocx.toml` an explicit declaration and strand the
    /// `OCX_TOOLCHAIN_*` tier below it. Same shape as
    /// [`absent_lazy_settings_leave_every_tier_none`], because it is the same
    /// rule.
    #[test]
    fn c012_absent_activate_and_pinned_leave_both_tiers_none() {
        let config = ProjectConfig::from_toml_str("[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse");
        assert_eq!(config.activate, None, "an undeclared `activate` is an absent tier");
        assert_eq!(config.pinned, None, "an undeclared `pinned` is an absent tier");
    }

    /// C-012 (E41): `activate` parses each of its three wire values, and each
    /// lands as its own mode.
    #[test]
    fn c012_activate_parses_each_of_its_three_wire_values() {
        for (wire, expected) in [
            ("env", ActivateMode::Env),
            ("bin", ActivateMode::Bin),
            ("none", ActivateMode::None),
        ] {
            let toml = format!("activate = \"{wire}\"\n\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n");
            let config = ProjectConfig::from_toml_str(&toml).unwrap_or_else(|e| panic!("`{wire}` must parse: {e:?}"));
            assert_eq!(config.activate, Some(expected), "`activate = \"{wire}\"`");
        }
    }

    /// C-012 / C-007 (E42): `pinned = false` stays distinguishable from an
    /// absent `pinned`.
    ///
    /// `Option<bool>`, not `bool`: a project that explicitly opts out must
    /// outrank `OCX_TOOLCHAIN_PINNED=true`, and a bare `bool` makes that
    /// declaration indistinguishable from silence.
    #[test]
    fn c012_pinned_keeps_an_explicit_false_distinct_from_absence() {
        let declared_false =
            ProjectConfig::from_toml_str("pinned = false\n\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse");
        let declared_true =
            ProjectConfig::from_toml_str("pinned = true\n\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse");
        let absent = ProjectConfig::from_toml_str("[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse");

        assert_eq!(declared_false.pinned, Some(false), "an explicit false is a declaration");
        assert_eq!(declared_true.pinned, Some(true));
        assert_eq!(absent.pinned, None, "silence is not a declaration");
    }

    /// C-012 (E43, E44, E48): a wrong-typed `activate` or `pinned` is refused
    /// on the FIRST pass, as a TOML shape fault, at exit 78.
    #[test]
    fn c012_a_wrong_typed_activate_or_pinned_is_refused_at_exit_78() {
        for toml in [
            "activate = 1\n",
            "activate = true\n",
            "pinned = \"true\"\n",
            "pinned = 1\n",
        ] {
            let pe = refuse_ocx_toml(toml);
            assert!(
                matches!(&pe.kind, ProjectErrorKind::TomlParse(_)),
                "{toml:?} is a TOML type fault; got {:?}",
                pe.kind
            );
        }
    }

    /// C-012 (E45–E47) versus C-006/C-007 — **the deliberate tier split, and
    /// the reason a test must not conflate the two.**
    ///
    /// An unknown `activate` value in `ocx.toml` REFUSES AT PARSE, exit 78: a
    /// file value is a config fault its author can fix. The same value in
    /// `OCX_TOOLCHAIN_ACTIVATE` WARNS ONCE and yields `None`, exit 0, and the
    /// ladder continues to the next tier — because C-007 makes the environment
    /// the WEAKEST tier, and a bad env value must never be able to fail a
    /// command.
    ///
    /// Three spellings, both tiers, one test, so the asymmetry is pinned in
    /// one place and cannot be "harmonised" later by someone who saw only one
    /// half. `""` is included because it is the one spelling whose env
    /// behaviour is *also* silent — unset, not invalid.
    #[test]
    fn c012_an_unknown_activate_value_refuses_in_the_file_while_the_env_tier_falls_through() {
        for value in ["always", "BIN", "Env", " bin", "bogus"] {
            let toml = format!("activate = \"{value}\"\n");
            let pe = refuse_ocx_toml(&toml);
            assert!(
                matches!(&pe.kind, ProjectErrorKind::TomlParse(_)),
                "C-012: `activate = \"{value}\"` in ocx.toml is a parse refusal; got {:?}",
                pe.kind
            );
        }

        let pe = refuse_ocx_toml("activate = \"\"\n");
        assert!(
            matches!(&pe.kind, ProjectErrorKind::TomlParse(_)),
            "C-012: an empty `activate` in ocx.toml is still an unknown value; got {:?}",
            pe.kind
        );

        // The other tier, same vocabulary, opposite outcome by design (C-006 /
        // C-007). Goes through the crate's `#[cfg(test)]` env seam, never
        // `std::env::set_var`, which is process-global and racy.
        let env = ocx_env::overrides::lock();
        for value in ["always", "bogus", " bin"] {
            env.set(&ocx_env::OCX_TOOLCHAIN_ACTIVATE, value);
            assert_eq!(
                ActivateMode::from_env(),
                None,
                "C-006: `OCX_TOOLCHAIN_ACTIVATE={value}` yields an ABSENT tier at exit 0, never a refusal"
            );
        }
        env.set(&ocx_env::OCX_TOOLCHAIN_ACTIVATE, "BIN");
        assert_eq!(
            ActivateMode::from_env(),
            Some(ActivateMode::Bin),
            "C-006/C-015: the env reader folds ASCII case, while the file tier refuses `BIN` — \
             `from_env` is the only folding reader and that asymmetry is deliberate"
        );
        env.set(&ocx_env::OCX_TOOLCHAIN_ACTIVATE, "");
        assert_eq!(
            ActivateMode::from_env(),
            None,
            "C-006: an empty env value is UNSET, silently — the same spelling the file tier refuses"
        );
    }

    /// C-012 (E49): the global `$OCX_HOME/ocx.toml` is read by the same
    /// loader, so it gets the same rules and the same exit 78.
    ///
    /// `ProjectConfig::from_path` is the entry point both tiers use
    /// (`command/toolchain_env.rs` reads the global file through it), and the
    /// parser is path-blind by construction — this asserts the loader itself
    /// applies C-012 rather than only the string constructor the tests above
    /// use.
    #[tokio::test]
    async fn c012_the_global_ocx_toml_is_parsed_by_the_same_loader_with_the_same_refusal() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("ocx.toml");

        tokio::fs::write(&path, "activate = \"always\"\n")
            .await
            .expect("write global ocx.toml");
        let _err = ProjectConfig::from_path(&path)
            .await
            .expect_err("an unknown `activate` must be refused wherever the file lives");

        tokio::fs::write(&path, "activate = \"bin\"\npinned = true\n")
            .await
            .expect("write global ocx.toml");
        let config = ProjectConfig::from_path(&path).await.expect("valid keys parse");
        assert_eq!(config.activate, Some(ActivateMode::Bin));
        assert_eq!(config.pinned, Some(true));
    }

    /// C-012 (E50): an absent `activate` / `pinned` is not serialized; a set
    /// one round-trips.
    ///
    /// Serialized to a `toml::Value` rather than to text: `ProjectConfig`
    /// declares its tables before its scalars, and TOML forbids a bare value
    /// after a table — the tree is what the assertion is actually about.
    /// This is what keeps the format-preserving `ocx add` writer from
    /// materialising two keys the author never wrote.
    #[test]
    fn c012_absent_activate_and_pinned_are_not_serialized_and_set_values_round_trip() {
        let absent = ProjectConfig::from_toml_str("[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse");
        let value = toml::Value::try_from(&absent).expect("serialize");
        let table = value.as_table().expect("a config serializes as a table");
        assert!(
            !table.contains_key("activate"),
            "an unset `activate` must not be emitted"
        );
        assert!(!table.contains_key("pinned"), "an unset `pinned` must not be emitted");

        let declared = ProjectConfig::from_toml_str(
            "activate = \"bin\"\npinned = true\n\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n",
        )
        .expect("parse");
        let value = toml::Value::try_from(&declared).expect("serialize");
        let table = value.as_table().expect("a config serializes as a table");
        assert_eq!(table.get("activate").and_then(toml::Value::as_str), Some("bin"));
        assert_eq!(table.get("pinned").and_then(toml::Value::as_bool), Some(true));
    }

    /// C-012 (E51): flipping `activate`, and separately `pinned`, must NOT
    /// change the declaration hash.
    ///
    /// Both are resolve-time policy, not tool bindings — the exclusion is by
    /// omission in `hash.rs`, so nothing annotates these fields as skipped and
    /// this test is the only thing between a future edit of `hash.rs` and a
    /// re-lock storm on every project that sets either key. Same shape as
    /// [`declaration_hash_unchanged_by_lazy_mode`], because it is the same
    /// rule.
    #[test]
    fn c012_declaration_hash_is_unchanged_by_an_activate_or_a_pinned_flip() {
        let base = "[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n";
        let with_activate = "activate = \"bin\"\n\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n";
        let with_pinned = "pinned = true\n\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n";

        let base_config = ProjectConfig::from_toml_str(base).expect("parse");
        let activate_config = ProjectConfig::from_toml_str(with_activate).expect("parse");
        let pinned_config = ProjectConfig::from_toml_str(with_pinned).expect("parse");

        // The parse assertions keep the green honest: without them a
        // regression that dropped both keys on the floor satisfies the hash
        // assertions trivially.
        assert_eq!(activate_config.activate, Some(ActivateMode::Bin));
        assert_eq!(pinned_config.pinned, Some(true));

        let expected = crate::declaration_hash(&base_config);
        assert_eq!(
            crate::declaration_hash(&activate_config),
            expected,
            "an `activate` flip must not invalidate ocx.lock"
        );
        assert_eq!(
            crate::declaration_hash(&pinned_config),
            expected,
            "a `pinned` flip must not invalidate ocx.lock"
        );
    }

    /// C-012 + C-014 (E52): the two new keys do not short-circuit the name
    /// validator — a file that declares both AND an off-charset tool key is
    /// still refused.
    ///
    /// The probe key is `"a b"`, not the former `bin`: C-073 deleted that
    /// refusal, so a `bin` probe would assert nothing about the validator
    /// running at all.
    #[test]
    fn c012_activate_and_pinned_do_not_short_circuit_the_name_validator() {
        let pe = refuse_ocx_toml("activate = \"bin\"\npinned = true\n\n[tools]\n\"a b\" = \"ocx.sh/x:1\"\n");
        assert!(
            matches!(&pe.kind, ProjectErrorKind::InvalidToolchainNameCharset { scope, name }
                if scope == "tools" && name == "a b"),
            "the name validator still runs beside the two new keys; got {:?}",
            pe.kind
        );
    }

    // ── C-001 / C-033 — keys an `ocx.toml` must refuse ──────────────────────

    /// A real self-signed CA (the test stack's Fulcio root), so the inline form
    /// the refusal below is fed is material a fleet consumer could actually
    /// seed a client from — not a placeholder that would be refused by spelling
    /// anyway.
    const EXTRA_CA_CERTS_FIXTURE_PEM: &str = include_str!("../../../test/sigstore/keys/fulcio-ca.crt.pem");

    /// The root-level `extra_ca_certs_pem` line carrying the fixture above.
    /// Literal multi-line string: no escapes, and TOML trims the newline
    /// right after the opening quotes, so the parsed value is byte-identical
    /// to the fixture.
    fn extra_ca_certs_pem_line() -> String {
        format!("extra_ca_certs_pem = '''\n{EXTRA_CA_CERTS_FIXTURE_PEM}'''\n")
    }

    /// C-001, DX-7: the project tier (`ocx.toml`, a different type) carries
    /// neither `extra_ca_certs` key — a cloned repository can never add a
    /// trust root. Refused as an unknown key: `ProjectErrorKind::TomlParse`,
    /// exit 78.
    ///
    /// The two keys it refuses are `config.toml`'s, and the config loader has
    /// its own tests that they are *accepted* there; this is the other half of
    /// that pair, and it belongs to the type that does the refusing.
    #[test]
    fn ocx_toml_carrying_an_extra_ca_certs_key_is_refused() {
        for payload in [
            "extra_ca_certs = \"corp-ca.pem\"\n\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n",
            &format!(
                "{}\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n",
                extra_ca_certs_pem_line()
            ),
        ] {
            let err = crate::ProjectConfig::from_toml_str(payload)
                .expect_err("ocx.toml must refuse either extra_ca_certs spelling");
            let crate::Error::Project(project_error) = &err else {
                panic!("expected a project-tier error, got {err:?}");
            };
            assert!(
                matches!(project_error.kind, crate::ProjectErrorKind::TomlParse(_)),
                "refused as an unknown key, not accepted-and-ignored; got {err:?}"
            );
        }
    }

    /// S-035(a), C-033, EC-CFG-001: `[shell]` written into an `ocx.toml` is a
    /// hard parse error, so the section can never reach `Config` through the
    /// project file at all — this pins the `deny_unknown_fields` door on
    /// `ProjectConfig`; `project::config`'s own
    /// `shell_section_in_ocx_toml_is_refused_by_name` pins the named-refusal
    /// door on the two-pass load path.
    ///
    /// This records the coupling C-033 flags as unrecorded: `ProjectConfig`'s
    /// `#[serde(deny_unknown_fields)]` is documented as a typo detector, and a
    /// security property in a different file rests on it. The explicit strip in
    /// `ConfigLoader::fold_project_tier` — pinned by that module's own
    /// `c033_a_project_tier_fold_cannot_contribute_shell_consent` — is what
    /// makes the property structural; this pins the second door shut.
    #[test]
    fn c033_shell_in_a_project_file_is_refused() {
        let refused = toml::from_str::<crate::ProjectConfig>("[shell]\nhook = true\n");
        assert!(
            refused.is_err(),
            "[shell] in an ocx.toml must be refused; shell integration is configured in config.toml"
        );
    }

    #[test]
    fn use_version_is_an_accepted_key() {
        let config = ProjectConfig::from_toml_str("use-version = \"0.8\"\n").expect("the key is read");
        assert_eq!(config.use_version.as_deref(), Some("0.8"));
        assert_eq!(config.clone(), config);
        assert_ne!(config, ProjectConfig::default());
    }

    #[test]
    fn use_version_key_is_validated() {
        const DIGEST: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        for good in [
            "8",
            "0.8",
            "0.8.3",
            "latest",
            "0.6.8_20261115222333",
            DIGEST,
            &format!("0.8@{DIGEST}"),
        ] {
            let config = ProjectConfig::from_toml_str(&format!("use-version = \"{good}\"\n")).expect(good);
            assert_eq!(
                config.use_version.as_deref(),
                Some(good),
                "the text is kept byte for byte"
            );
        }
        for bad in [
            "\"none\"",
            "\"\"",
            "8",
            "true",
            "[\"0.8\"]",
            "{ tag = \"0.8\" }",
            "\"latest!\"",
            "\">=0.8\"",
        ] {
            let err = ProjectConfig::from_toml_str(&format!("use-version = {bad}\n")).expect_err(bad);
            let crate::Error::Project(project_error) = &err else {
                panic!("{bad}: expected a project-tier error, got {err:?}");
            };
            assert!(
                matches!(project_error.kind, crate::ProjectErrorKind::UseVersionInvalid { .. }),
                "{bad}: {err:?}"
            );
        }

        // Below a table the line is a tool binding, and the message says where it belongs.
        for text in [
            "[tools]\nuse-version = \"0.8\"\n",
            "[group.ci.tools]\nuse-version = \"0.8\"\n",
        ] {
            let message = ProjectConfig::from_toml_str(text).expect_err(text).to_string();
            assert!(message.contains("missing a registry"), "{message}");
            assert!(message.contains("above the first table"), "{message}");
        }
        let message = ProjectConfig::from_toml_str("[tools]\ncmake = \"3\"\n")
            .expect_err("no registry")
            .to_string();
        assert!(!message.contains("above the first table"), "{message}");

        let tools = "[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n";
        let with = ProjectConfig::from_toml_str(&format!("use-version = \"0.8\"\n{tools}")).expect("parses");
        let without = ProjectConfig::from_toml_str(tools).expect("parses");
        assert_eq!(with.declaration_hash_cached(), without.declaration_hash_cached());
    }

    #[tokio::test]
    async fn use_version_is_refused_in_the_global_file_only() {
        let home = tempfile::tempdir().expect("tempdir");
        let elsewhere = tempfile::tempdir().expect("tempdir");
        let global = ProjectConfig::global_manifest_path(home.path());
        std::fs::write(&global, "use-version = \"0.8\"\n").expect("write ocx.toml");
        let config = ProjectConfig::from_path(&global)
            .await
            .expect("the parser knows no home");

        // Another spelling of the same file is the same file.
        let detour = home.path().join(".").join("ocx.toml");
        for path in [&global, &detour] {
            let err = config
                .refuse_global_use_version(path, home.path())
                .await
                .expect_err("the global file cannot choose a version");
            let message = err.to_string();
            assert!(message.contains("ocx self update"), "{message}");
            assert!(message.contains("ocx.toml"), "{message}");
        }
        config
            .refuse_global_use_version(&elsewhere.path().join("ocx.toml"), home.path())
            .await
            .expect("a project file may have the key");
        ProjectConfig::default()
            .refuse_global_use_version(&global, home.path())
            .await
            .expect("without the key there is nothing to refuse");
    }

    #[test]
    fn a_misspelled_trust_key_still_parses() {
        let config = ProjectConfig::from_toml_str("[[trust.policy]]\nscope = \"a\"\nbuider = \"x\"\nsigners = []\n")
            .expect("a misspelled trust key stays tolerated");
        assert_eq!(config.trust_policies().len(), 1);
    }

    // ── platform lists and `required-platforms` ─────────────────────────────

    const LISTED: &str = r#"required-platforms = ["linux/amd64+libc.glibc", "linux/arm64/v8"]

[tools]
asciinema = { package = "ocx.sh/asciinema", platforms = ["linux", "darwin/arm64"] }
bare = { package = "ocx.sh/bare:1" }
uv = "ocx.sh/uv:1"

[group.ci.tools]
asciinema = { from = "default" }
bare = { from = "default" }
jq = { package = "ocx.sh/jq:1", platforms = ["windows"] }
"#;

    fn list(values: &[&str]) -> Vec<PlatformFilter> {
        values.iter().map(|v| v.parse().expect("filter")).collect()
    }

    #[test]
    fn both_tool_forms_parse_and_lists_follow_the_tool() {
        let config = ProjectConfig::from_toml_str(LISTED).expect("parse");
        assert_eq!(config.tools["asciinema"].to_string(), "ocx.sh/asciinema:latest");
        assert_eq!(config.platforms["asciinema"], list(&["linux", "darwin/arm64"]));
        assert_eq!(config.platforms.len(), 1, "a tool without a list has no entry");

        let ci = &config.groups["ci"];
        assert_eq!(ci.platforms["asciinema"], config.platforms["asciinema"]);
        assert_eq!(ci.platforms["jq"], list(&["windows"]));
        assert_eq!(ci.platforms.len(), 2);
        assert_eq!(config.required_platforms.len(), 2);

        let plain = ProjectConfig::from_toml_str("[tools]\nbare = \"ocx.sh/bare:1\"\n").expect("parse");
        let table = ProjectConfig::from_toml_str("[tools]\nbare = { package = \"ocx.sh/bare:1\" }\n").expect("parse");
        assert_eq!(plain, table);
    }

    #[test]
    fn needs_is_true_without_a_list_and_else_when_one_value_admits() {
        let config = ProjectConfig::from_toml_str(LISTED).expect("parse");
        let linux: Platform = "linux/amd64".parse().expect("platform");
        let windows: Platform = "windows/amd64".parse().expect("platform");
        assert!(config.needs("default", "uv", &windows));
        assert!(config.needs("default", "asciinema", &linux));
        assert!(!config.needs("default", "asciinema", &windows));
        assert!(!config.needs("ci", "asciinema", &windows));
        assert!(config.needs("ci", "jq", &windows));
        assert!(!config.needs("ci", "jq", &linux));
    }

    #[test]
    fn equality_and_clone_cover_the_platform_fields() {
        let config = ProjectConfig::from_toml_str(LISTED).expect("parse");
        assert_eq!(config.clone(), config);

        let mut without_list = config.clone();
        without_list.platforms.clear();
        assert_ne!(without_list, config);
        let mut without_required = config.clone();
        without_required.required_platforms.clear();
        assert_ne!(without_required, config);
    }

    #[test]
    fn required_platforms_serialize_as_strings() {
        let config = ProjectConfig::from_toml_str("required-platforms = [\"linux/amd64\"]\n").expect("parse");
        let value = serde_json::to_value(&config).expect("serialize");
        assert_eq!(value["required-platforms"], serde_json::json!(["linux/amd64"]));
        let back: ProjectConfig = serde_json::from_value(value).expect("deserialize");
        assert_eq!(back.required_platforms, config.required_platforms);
    }

    fn refusal(toml: &str) -> String {
        let error = ProjectConfig::from_toml_str(toml).expect_err(toml);
        assert_eq!(
            ocx_exit::ClassifyExitCode::classify(&error),
            Some(ocx_exit::ExitCode::ConfigError),
            "{toml}"
        );
        let mut message = error.to_string();
        let mut source = std::error::Error::source(&error);
        while let Some(cause) = source {
            message = format!("{message}: {cause}");
            source = cause.source();
        }
        message
    }

    #[test]
    fn a_wrong_tool_table_names_table_tool_and_value() {
        let cases: &[(&str, &[&str])] = &[
            (
                r#"{ package = "ocx.sh/a", platforms = ["macos"] }"#,
                &["'macos'", "darwin"],
            ),
            (r#"{ package = "ocx.sh/a", platforms = ["any"] }"#, &["'any'"]),
            (r#"{ package = "ocx.sh/a", platforms = [] }"#, &["empty"]),
            (r#"{ package = "ocx.sh/a", platforms = [1] }"#, &["string", "1"]),
            (
                r#"{ package = "ocx.sh/a", platforms = "linux" }"#,
                &["array", "\"linux\""],
            ),
            (
                r#"{ package = "ocx.sh/a", platform = ["linux"] }"#,
                &["unknown key `platform`"],
            ),
            (r#"{ platforms = ["linux"] }"#, &["missing `package`"]),
            (r#"{ package = 1 }"#, &["`package`", "1"]),
            ("1", &["string or a table", "1"]),
        ];
        for (value, expected) in cases {
            for (table, text) in [
                ("tools", format!("[tools]\ntool = {value}\n")),
                ("group.ci.tools", format!("[group.ci.tools]\ntool = {value}\n")),
            ] {
                let message = refusal(&text);
                for phrase in [table, "'tool'"].iter().chain(*expected) {
                    assert!(message.contains(phrase), "{text}: lacks {phrase}: {message}");
                }
            }
        }
    }

    #[test]
    fn a_from_table_takes_no_other_key_and_stays_out_of_tools() {
        let head = "[tools]\nuv = \"ocx.sh/uv:1\"\n[group.ci.tools]\n";
        for (value, phrase) in [
            (r#"{ from = "default", platforms = ["linux"] }"#, "`platforms`"),
            (r#"{ from = "default", package = "ocx.sh/uv" }"#, "`package`"),
            (r#"{ from = "default", extra = 1 }"#, "`extra`"),
            (r#"{ from = 1 }"#, "`from`"),
        ] {
            let message = refusal(&format!("{head}uv = {value}\n"));
            for expected in ["group.ci.tools", "'uv'", phrase] {
                assert!(message.contains(expected), "{value}: lacks {expected}: {message}");
            }
        }
        let message = refusal("[tools]\nuv = { from = \"default\" }\n");
        assert!(message.contains("`from`") && message.contains("'uv'"), "{message}");
    }

    #[test]
    fn a_wrong_required_platform_is_refused_with_a_hint() {
        for (value, expected) in [
            ("macos", "darwin"),
            ("macos/arm64", "darwin"),
            ("linux/x86_64", "amd64"),
            ("linux/aarch64/v8", "arm64"),
            ("linux", "for example linux/amd64"),
            ("linux+libc.glibc", "for example linux/amd64+libc.glibc"),
            ("any", "any"),
            ("linux/amd64+libc.uclibc", "libc.uclibc"),
            ("linux/arm64/v8+libc.uclibc", "libc.uclibc"),
            ("darwin/arm64+libc.glibc", "linux only"),
            ("linux/arm64/", "linux/arm64/"),
        ] {
            let message = refusal(&format!("required-platforms = [\"{value}\"]\n"));
            for phrase in [value, expected] {
                assert!(message.contains(phrase), "{value}: lacks {phrase}: {message}");
            }
        }
        let message = refusal("required-platforms = []\n");
        assert!(message.contains("remove the key"), "{message}");
    }

    #[test]
    fn the_schema_describes_both_tool_forms_and_required_platforms() {
        let schema = schemars::schema_for!(ProjectConfig);
        let value = schema.as_value();
        for pointer in [
            "/properties/tools/additionalProperties/oneOf/1/properties/platforms",
            "/properties/required-platforms/items",
        ] {
            assert!(value.pointer(pointer).is_some(), "missing {pointer}");
        }
        let mut generator = schemars::SchemaGenerator::default();
        let group = group_tools_schema(&mut generator);
        assert!(
            group
                .as_value()
                .pointer("/additionalProperties/oneOf/2/properties/platforms")
                .is_some()
        );
    }
}
