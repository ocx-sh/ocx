// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! One function per command, and the arguments each takes.

use std::path::PathBuf;

use super::runtime::{Error, Ocx, Outcome, Raw};
use super::types::{
    About, AnnounceReport, Catalog, ClaimReport, Clean, ConfigSetupData, ConfigTestData, ConfigUpdateData,
    ConfigUpgradeReport, ConfigWhyReport, CopyReport, ExportReport, ImportReport, IndexSignReport, InspectReport,
    Installs, LocatedPaths, LockReport, LoginResult, LogoutResult, PackageCascadeCheck, PackageCascadeRepair,
    PackageDescriptions, PackageReceipt, PatchFreezeReport, PatchPublishReport, PatchSyncReport, PatchWhyReport, Paths,
    PruneOutcome, PushReport, RegenerateReport, Removed, SelfSetupData, StatusReport, Tags, VendorReport,
    VerificationReport,
};
use super::wire::{Argv, Hyphen, Presence, Secret};

/// The options `ocx` takes before its subcommand. The SDK sets `--format` itself and never passes
/// `--quiet`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct GlobalOptions {
    /// Path to the OCX configuration file \[env: `OCX_CONFIG`\]
    config: Option<PathBuf>,
    /// Project directory, or the project file itself (project-tier toolchain config) \[env:
    /// `OCX_PROJECT`\]
    project: Option<PathBuf>,
    /// Select the global toolchain (`$OCX_HOME/ocx.toml`) as the project file in effect, instead of
    /// discovering a project by CWD walk
    global: bool,
    /// Route mutable lookups (tag list, catalog, tag->manifest) to the remote registry instead of
    /// the local index \[env: `OCX_REMOTE`\]
    remote: bool,
    /// Disable all network access \[env: `OCX_OFFLINE`\]
    offline: bool,
    /// Freeze tag resolution to the local index; never fetch an unknown tag \[env: `OCX_FROZEN`\]
    frozen: bool,
    /// Limit how many root packages are pulled at once (default: unbounded) \[env: `OCX_JOBS`\]
    jobs: Option<i64>,
    /// Overrides the local index home directory \[env: `OCX_INDEX`\]
    index: Option<PathBuf>,
    /// Directory searched, read-only, for blobs before a registry is contacted \[env:
    /// `OCX_BLOB_DIR`\] \[config: blobs.dirs\]
    blob_dir: Vec<PathBuf>,
    /// Directory where blobs fetched from a registry are kept for later runs \[env:
    /// `OCX_BLOB_CACHE_DIR`\] \[config: `blobs.cache_dir`\]
    blob_cache_dir: Option<PathBuf>,
    /// The log level to use \[env: `OCX_LOG_LEVEL`\]
    log_level: Option<String>,
    /// When to use ANSI colors in output
    color: Option<String>,
}

impl GlobalOptions {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Path to the OCX configuration file \[env: `OCX_CONFIG`\]
    #[must_use]
    pub fn with_config(mut self, value: impl Into<PathBuf>) -> Self {
        self.config = Some(value.into());
        self
    }

    /// Project directory, or the project file itself (project-tier toolchain config) \[env:
    /// `OCX_PROJECT`\]
    #[must_use]
    pub fn with_project(mut self, value: impl Into<PathBuf>) -> Self {
        self.project = Some(value.into());
        self
    }

    /// Select the global toolchain (`$OCX_HOME/ocx.toml`) as the project file in effect, instead of
    /// discovering a project by CWD walk
    #[must_use]
    pub fn with_global(mut self, value: bool) -> Self {
        self.global = value;
        self
    }

    /// Route mutable lookups (tag list, catalog, tag->manifest) to the remote registry instead of
    /// the local index \[env: `OCX_REMOTE`\]
    #[must_use]
    pub fn with_remote(mut self, value: bool) -> Self {
        self.remote = value;
        self
    }

    /// Disable all network access \[env: `OCX_OFFLINE`\]
    #[must_use]
    pub fn with_offline(mut self, value: bool) -> Self {
        self.offline = value;
        self
    }

    /// Freeze tag resolution to the local index; never fetch an unknown tag \[env: `OCX_FROZEN`\]
    #[must_use]
    pub fn with_frozen(mut self, value: bool) -> Self {
        self.frozen = value;
        self
    }

    /// Limit how many root packages are pulled at once (default: unbounded) \[env: `OCX_JOBS`\]
    #[must_use]
    pub fn with_jobs(mut self, value: i64) -> Self {
        self.jobs = Some(value);
        self
    }

    /// Overrides the local index home directory \[env: `OCX_INDEX`\]
    #[must_use]
    pub fn with_index(mut self, value: impl Into<PathBuf>) -> Self {
        self.index = Some(value.into());
        self
    }

    /// Directory searched, read-only, for blobs before a registry is contacted \[env:
    /// `OCX_BLOB_DIR`\] \[config: blobs.dirs\]
    #[must_use]
    pub fn with_blob_dir(mut self, value: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        self.blob_dir = value.into_iter().map(Into::into).collect();
        self
    }

    /// Directory where blobs fetched from a registry are kept for later runs \[env:
    /// `OCX_BLOB_CACHE_DIR`\] \[config: `blobs.cache_dir`\]
    #[must_use]
    pub fn with_blob_cache_dir(mut self, value: impl Into<PathBuf>) -> Self {
        self.blob_cache_dir = Some(value.into());
        self
    }

    /// The log level to use \[env: `OCX_LOG_LEVEL`\]
    #[must_use]
    pub fn with_log_level(mut self, value: impl Into<String>) -> Self {
        self.log_level = Some(value.into());
        self
    }

    /// When to use ANSI colors in output
    #[must_use]
    pub fn with_color(mut self, value: impl Into<String>) -> Self {
        self.color = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("config", &self.config, Presence::Optional, &[]);
        argv.flag("project", &self.project, Presence::Optional, &[]);
        argv.switch("global", self.global);
        argv.switch("remote", self.remote);
        argv.switch("offline", self.offline);
        argv.switch("frozen", self.frozen);
        argv.flag(
            "jobs",
            self.jobs.map(|number| number.to_string()),
            Presence::Optional,
            &[],
        );
        argv.flag("index", &self.index, Presence::Optional, &[]);
        argv.flag("blob-dir", &self.blob_dir, Presence::Optional, &[]);
        argv.flag("blob-cache-dir", &self.blob_cache_dir, Presence::Optional, &[]);
        argv.flag(
            "log-level",
            &self.log_level,
            Presence::Optional,
            &["trace", "debug", "info", "warn", "error", "off"],
        );
        argv.flag("color", &self.color, Presence::Optional, &["auto", "always", "never"]);
    }
}

/// The arguments of `ocx add`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct AddArgs {
    /// Named group to add the bindings to. Defaults to the implicit `\[tools\]` table when omitted
    group: Option<String>,
    /// Materialize resolved packages into the object store, installing on a local miss
    pull: bool,
    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    no_pull: bool,
    /// Also delete each package this command unlinks, when nothing else references it
    purge: bool,
    /// Leave unlinked packages on disk for `ocx clean`. The default
    no_purge: bool,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Tool identifiers to add, each optionally prefixed with `NAME=` (e.g.
    /// `ocx.sh/nodejs/node:24`, `glab=ocx.sh/gitlab/cli`)
    identifiers: Vec<String>,
}

impl AddArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifiers: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            group: None,
            pull: false,
            no_pull: false,
            purge: false,
            no_purge: false,
            platform: None,
            identifiers: identifiers.into_iter().map(Into::into).collect(),
        }
    }

    /// Named group to add the bindings to. Defaults to the implicit `\[tools\]` table when omitted
    #[must_use]
    pub fn with_group(mut self, value: impl Into<String>) -> Self {
        self.group = Some(value.into());
        self
    }

    /// Materialize resolved packages into the object store, installing on a local miss
    #[must_use]
    pub fn with_pull(mut self, value: bool) -> Self {
        self.pull = value;
        self
    }

    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    #[must_use]
    pub fn with_no_pull(mut self, value: bool) -> Self {
        self.no_pull = value;
        self
    }

    /// Also delete each package this command unlinks, when nothing else references it
    #[must_use]
    pub fn with_purge(mut self, value: bool) -> Self {
        self.purge = value;
        self
    }

    /// Leave unlinked packages on disk for `ocx clean`. The default
    #[must_use]
    pub fn with_no_purge(mut self, value: bool) -> Self {
        self.no_purge = value;
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("group", &self.group, Presence::Optional, &[]);
        argv.switch("pull", self.pull);
        argv.switch("no-pull", self.no_pull);
        argv.switch("purge", self.purge);
        argv.switch("no-purge", self.no_purge);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.positional("identifiers", &self.identifiers, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx clean`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CleanArgs {
    /// Show what would be removed without actually removing anything
    dry_run: bool,
    /// Ignore the project registry and collect all unreferenced packages, including those held by
    /// other projects' `ocx.lock` files
    force: bool,
}

impl CleanArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Show what would be removed without actually removing anything
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Ignore the project registry and collect all unreferenced packages, including those held by
    /// other projects' `ocx.lock` files
    #[must_use]
    pub fn with_force(mut self, value: bool) -> Self {
        self.force = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("dry-run", self.dry_run);
        argv.switch("force", self.force);
    }
}

/// The arguments of `ocx config push`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct ConfigPushArgs {
    /// Identifier under which the config is published (e.g. `corp/ocx-config:user-1.4.2`)
    identifier: String,
    /// Update rolling variant tags derived from the version tag
    cascade: bool,
    /// Publish the older package form instead of a `config.v2` document
    legacy_package: bool,
    /// Fail the push when it would print a notice about the chain
    deny_notices: bool,
    /// Sign the pushed document before any tag is written
    sign: bool,
    /// Fulcio CA endpoint (the keyless certificate issuer)
    fulcio_url: Option<String>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Read the OIDC identity token from this file (highest precedence)
    identity_token_file: Option<PathBuf>,
    /// Read the OIDC identity token from stdin (second precedence)
    identity_token_stdin: Option<Secret>,
    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    no_tty: bool,
    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    signature_format: Option<String>,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    rekor_upload: bool,
    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    no_rekor_upload: bool,
    /// Platform entry written into the package index. Defaults to `any`
    platform: Option<String>,
    /// The config file to publish (its content is staged as `config.toml`)
    config: PathBuf,
}

impl ConfigPushArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>, config: impl Into<PathBuf>) -> Self {
        Self {
            identifier: identifier.into(),
            cascade: false,
            legacy_package: false,
            deny_notices: false,
            sign: false,
            fulcio_url: None,
            rekor_url: None,
            identity_token_file: None,
            identity_token_stdin: None,
            no_tty: false,
            signature_format: None,
            key: None,
            rekor_upload: false,
            no_rekor_upload: false,
            platform: None,
            config: config.into(),
        }
    }

    /// Update rolling variant tags derived from the version tag
    #[must_use]
    pub fn with_cascade(mut self, value: bool) -> Self {
        self.cascade = value;
        self
    }

    /// Publish the older package form instead of a `config.v2` document
    #[must_use]
    pub fn with_legacy_package(mut self, value: bool) -> Self {
        self.legacy_package = value;
        self
    }

    /// Fail the push when it would print a notice about the chain
    #[must_use]
    pub fn with_deny_notices(mut self, value: bool) -> Self {
        self.deny_notices = value;
        self
    }

    /// Sign the pushed document before any tag is written
    #[must_use]
    pub fn with_sign(mut self, value: bool) -> Self {
        self.sign = value;
        self
    }

    /// Fulcio CA endpoint (the keyless certificate issuer)
    #[must_use]
    pub fn with_fulcio_url(mut self, value: impl Into<String>) -> Self {
        self.fulcio_url = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Read the OIDC identity token from this file (highest precedence)
    #[must_use]
    pub fn with_identity_token_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.identity_token_file = Some(value.into());
        self
    }

    /// Read the OIDC identity token from stdin (second precedence)
    #[must_use]
    pub fn with_identity_token_stdin(mut self, value: Secret) -> Self {
        self.identity_token_stdin = Some(value);
        self
    }

    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    #[must_use]
    pub fn with_no_tty(mut self, value: bool) -> Self {
        self.no_tty = value;
        self
    }

    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    #[must_use]
    pub fn with_signature_format(mut self, value: impl Into<String>) -> Self {
        self.signature_format = Some(value.into());
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_rekor_upload(mut self, value: bool) -> Self {
        self.rekor_upload = value;
        self
    }

    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_no_rekor_upload(mut self, value: bool) -> Self {
        self.no_rekor_upload = value;
        self
    }

    /// Platform entry written into the package index. Defaults to `any`
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("identifier", [&self.identifier], Presence::Required, &[]);
        argv.switch("cascade", self.cascade);
        argv.switch("legacy-package", self.legacy_package);
        argv.switch("deny-notices", self.deny_notices);
        argv.switch("sign", self.sign);
        argv.flag("fulcio-url", &self.fulcio_url, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.flag(
            "identity-token-file",
            &self.identity_token_file,
            Presence::Optional,
            &[],
        );
        argv.secret("identity-token-stdin", self.identity_token_stdin.as_ref());
        argv.switch("no-tty", self.no_tty);
        argv.flag(
            "signature-format",
            &self.signature_format,
            Presence::Optional,
            &["bundle", "simplesigning", "both"],
        );
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.switch("rekor-upload", self.rekor_upload);
        argv.switch("no-rekor-upload", self.no_rekor_upload);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.positional("config", [&self.config], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx config setup`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfigSetupArgs {
    /// Adopt this managed-config source; an empty string clears the seed and deletes the snapshot
    /// \[env: `OCX_MANAGED_CONFIG`\] \[config: managed.source\]
    managed_config: Option<String>,
    /// Report the intended actions without writing anything
    dry_run: bool,
    /// Overwrite a `\[managed\]` fence that carries user edits (the dirty state)
    force: bool,
}

impl ConfigSetupArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adopt this managed-config source; an empty string clears the seed and deletes the snapshot
    /// \[env: `OCX_MANAGED_CONFIG`\] \[config: managed.source\]
    #[must_use]
    pub fn with_managed_config(mut self, value: impl Into<String>) -> Self {
        self.managed_config = Some(value.into());
        self
    }

    /// Report the intended actions without writing anything
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Overwrite a `\[managed\]` fence that carries user edits (the dirty state)
    #[must_use]
    pub fn with_force(mut self, value: bool) -> Self {
        self.force = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("managed-config", &self.managed_config, Presence::Optional, &[]);
        argv.switch("dry-run", self.dry_run);
        argv.switch("force", self.force);
    }
}

/// The arguments of `ocx config test`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigTestArgs {
    /// Check the file as the older package payload instead of a `config.v2` document
    legacy_package: bool,
    /// The config file to check
    config: PathBuf,
}

impl ConfigTestArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(config: impl Into<PathBuf>) -> Self {
        Self {
            legacy_package: false,
            config: config.into(),
        }
    }

    /// Check the file as the older package payload instead of a `config.v2` document
    #[must_use]
    pub fn with_legacy_package(mut self, value: bool) -> Self {
        self.legacy_package = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("legacy-package", self.legacy_package);
        argv.positional("config", [&self.config], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx config update`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfigUpdateArgs {
    /// Version to sync: tag, `sha256:<hex>`, or `tag@sha256:<hex>`
    version: Option<String>,
    /// Report the managed-config tier's status and write nothing
    check: bool,
    /// Pause the background refresh for a duration (default: none)
    pause: Option<String>,
    /// Clear an active pause and refresh immediately
    resume: bool,
}

impl ConfigUpdateArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Version to sync: tag, `sha256:<hex>`, or `tag@sha256:<hex>`
    #[must_use]
    pub fn with_version(mut self, value: impl Into<String>) -> Self {
        self.version = Some(value.into());
        self
    }

    /// Report the managed-config tier's status and write nothing
    #[must_use]
    pub fn with_check(mut self, value: bool) -> Self {
        self.check = value;
        self
    }

    /// Pause the background refresh for a duration (default: none)
    #[must_use]
    pub fn with_pause(mut self, value: impl Into<String>) -> Self {
        self.pause = Some(value.into());
        self
    }

    /// Clear an active pause and refresh immediately
    #[must_use]
    pub fn with_resume(mut self, value: bool) -> Self {
        self.resume = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("version", &self.version, Presence::Optional, Hyphen::Refuse);
        argv.switch("check", self.check);
        argv.flag("pause", &self.pause, Presence::Optional, &[]);
        argv.switch("resume", self.resume);
    }
}

/// The arguments of `ocx config upgrade`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfigUpgradeArgs {
    /// Report the offered successor without moving
    check: bool,
    /// Forget the recorded move and return to the previous configuration
    revert: bool,
}

impl ConfigUpgradeArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Report the offered successor without moving
    #[must_use]
    pub fn with_check(mut self, value: bool) -> Self {
        self.check = value;
        self
    }

    /// Forget the recorded move and return to the previous configuration
    #[must_use]
    pub fn with_revert(mut self, value: bool) -> Self {
        self.revert = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("check", self.check);
        argv.switch("revert", self.revert);
    }
}

/// The arguments of `ocx config why`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfigWhyArgs {
    /// Dotted configuration key to explain (e.g. `registry.default`)
    key: Option<String>,
}

impl ConfigWhyArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Dotted configuration key to explain (e.g. `registry.default`)
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("key", &self.key, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx direnv export`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirenvExportArgs {
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Materialize resolved packages into the object store, installing on a local miss
    pull: bool,
    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    no_pull: bool,
    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    lazy_mode: Option<String>,
}

impl DirenvExportArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Materialize resolved packages into the object store, installing on a local miss
    #[must_use]
    pub fn with_pull(mut self, value: bool) -> Self {
        self.pull = value;
        self
    }

    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    #[must_use]
    pub fn with_no_pull(mut self, value: bool) -> Self {
        self.no_pull = value;
        self
    }

    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    #[must_use]
    pub fn with_lazy_mode(mut self, value: impl Into<String>) -> Self {
        self.lazy_mode = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.switch("pull", self.pull);
        argv.switch("no-pull", self.no_pull);
        argv.flag("lazy-mode", &self.lazy_mode, Presence::Optional, &["never", "always"]);
    }
}

/// The arguments of `ocx direnv init`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirenvInitArgs {
    /// Overwrite an existing `.envrc` in the current directory. Without it, an existing file exits
    /// 78 and is left untouched
    force: bool,
}

impl DirenvInitArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Overwrite an existing `.envrc` in the current directory. Without it, an existing file exits
    /// 78 and is left untouched
    #[must_use]
    pub fn with_force(mut self, value: bool) -> Self {
        self.force = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("force", self.force);
    }
}

/// The arguments of `ocx env`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct EnvArgs {
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Target shell for eval-safe export lines. A bare `--shell` autodetects it from `$SHELL` or
    /// the parent process and exits 64 when undetectable
    shell: Option<String>,
    /// Write the composed environment into a CI system's persistence channel. Bare `--ci`
    /// autodetects the provider and exits 64 when none is found
    ci: Option<String>,
    /// Write the `GitLab` export to this file instead of stdout
    export_file: Option<PathBuf>,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Materialize resolved packages into the object store, installing on a local miss
    pull: bool,
    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    no_pull: bool,
    /// Add a package that `ocx.toml` does not pin to the composed environment
    with: Vec<String>,
    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    lazy_mode: Option<String>,
    /// Compose digest paths instead of the toolchain links
    pinned: bool,
    /// Compose through the toolchain links instead of digest paths
    no_pinned: bool,
    /// Annotate each entry with its origin package or companion identifier
    show_patches: bool,
}

impl EnvArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Target shell for eval-safe export lines. A bare `--shell` autodetects it from `$SHELL` or
    /// the parent process and exits 64 when undetectable
    #[must_use]
    pub fn with_shell(mut self, value: impl Into<String>) -> Self {
        self.shell = Some(value.into());
        self
    }

    /// Write the composed environment into a CI system's persistence channel. Bare `--ci`
    /// autodetects the provider and exits 64 when none is found
    #[must_use]
    pub fn with_ci(mut self, value: impl Into<String>) -> Self {
        self.ci = Some(value.into());
        self
    }

    /// Write the `GitLab` export to this file instead of stdout
    #[must_use]
    pub fn with_export_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.export_file = Some(value.into());
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Materialize resolved packages into the object store, installing on a local miss
    #[must_use]
    pub fn with_pull(mut self, value: bool) -> Self {
        self.pull = value;
        self
    }

    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    #[must_use]
    pub fn with_no_pull(mut self, value: bool) -> Self {
        self.no_pull = value;
        self
    }

    /// Add a package that `ocx.toml` does not pin to the composed environment
    #[must_use]
    pub fn with_with(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.with = value.into_iter().map(Into::into).collect();
        self
    }

    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    #[must_use]
    pub fn with_lazy_mode(mut self, value: impl Into<String>) -> Self {
        self.lazy_mode = Some(value.into());
        self
    }

    /// Compose digest paths instead of the toolchain links
    #[must_use]
    pub fn with_pinned(mut self, value: bool) -> Self {
        self.pinned = value;
        self
    }

    /// Compose through the toolchain links instead of digest paths
    #[must_use]
    pub fn with_no_pinned(mut self, value: bool) -> Self {
        self.no_pinned = value;
        self
    }

    /// Annotate each entry with its origin package or companion identifier
    #[must_use]
    pub fn with_show_patches(mut self, value: bool) -> Self {
        self.show_patches = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.flag(
            "shell",
            &self.shell,
            Presence::Optional,
            &[
                "ash",
                "ksh",
                "dash",
                "bash",
                "elvish",
                "fish",
                "batch",
                "powershell",
                "zsh",
                "nushell",
            ],
        );
        argv.flag("ci", &self.ci, Presence::Optional, &["github", "gitlab"]);
        argv.flag("export-file", &self.export_file, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("pull", self.pull);
        argv.switch("no-pull", self.no_pull);
        argv.flag("with", &self.with, Presence::Optional, &[]);
        argv.flag("lazy-mode", &self.lazy_mode, Presence::Optional, &["never", "always"]);
        argv.switch("pinned", self.pinned);
        argv.switch("no-pinned", self.no_pinned);
        argv.switch("show-patches", self.show_patches);
    }
}

/// The arguments of `ocx exec`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct ExecArgs {
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Remove every value OCX applied to the calling environment before composing
    isolate: bool,
    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    clean: bool,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    lazy_mode: Option<String>,
    /// Compose digest paths instead of the toolchain links
    pinned: bool,
    /// Compose through the toolchain links instead of digest paths
    no_pinned: bool,
    /// Directory to write this invocation's execution record into \[env: `OCX_RECORDS_DIR`\]
    /// \[config: records.dir\]
    dir: Option<PathBuf>,
    /// Filename template for the record, e.g. `{time}-{host}-{pid}.json` \[env:
    /// `OCX_RECORDS_NAME`\] \[config: records.name\]
    name: Option<String>,
    /// Add a package that `ocx.toml` does not pin to the composed environment
    with: Vec<String>,
    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    consent: bool,
    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    no_consent: bool,
    /// Binding names to compose into the child env. Each name must resolve unambiguously inside the
    /// selected scope. Only the named tools are resolved to a host leaf, so an unrelated tool in
    /// scope that ships no leaf for this host does not block the run. An empty list means "every
    /// binding in scope"; then every tool must resolve
    names: Vec<String>,
    /// Command to execute, with arguments. The command runs with the composed package env. `--` is
    /// mandatory and one or more argv tokens are required
    argv: Vec<String>,
}

impl ExecArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(argv: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            groups: Vec::new(),
            isolate: false,
            clean: false,
            env: Vec::new(),
            lazy_mode: None,
            pinned: false,
            no_pinned: false,
            dir: None,
            name: None,
            with: Vec::new(),
            consent: false,
            no_consent: false,
            names: Vec::new(),
            argv: argv.into_iter().map(Into::into).collect(),
        }
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Remove every value OCX applied to the calling environment before composing
    #[must_use]
    pub fn with_isolate(mut self, value: bool) -> Self {
        self.isolate = value;
        self
    }

    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    #[must_use]
    pub fn with_clean(mut self, value: bool) -> Self {
        self.clean = value;
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    #[must_use]
    pub fn with_lazy_mode(mut self, value: impl Into<String>) -> Self {
        self.lazy_mode = Some(value.into());
        self
    }

    /// Compose digest paths instead of the toolchain links
    #[must_use]
    pub fn with_pinned(mut self, value: bool) -> Self {
        self.pinned = value;
        self
    }

    /// Compose through the toolchain links instead of digest paths
    #[must_use]
    pub fn with_no_pinned(mut self, value: bool) -> Self {
        self.no_pinned = value;
        self
    }

    /// Directory to write this invocation's execution record into \[env: `OCX_RECORDS_DIR`\]
    /// \[config: records.dir\]
    #[must_use]
    pub fn with_dir(mut self, value: impl Into<PathBuf>) -> Self {
        self.dir = Some(value.into());
        self
    }

    /// Filename template for the record, e.g. `{time}-{host}-{pid}.json` \[env:
    /// `OCX_RECORDS_NAME`\] \[config: records.name\]
    #[must_use]
    pub fn with_name(mut self, value: impl Into<String>) -> Self {
        self.name = Some(value.into());
        self
    }

    /// Add a package that `ocx.toml` does not pin to the composed environment
    #[must_use]
    pub fn with_with(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.with = value.into_iter().map(Into::into).collect();
        self
    }

    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    #[must_use]
    pub fn with_consent(mut self, value: bool) -> Self {
        self.consent = value;
        self
    }

    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    #[must_use]
    pub fn with_no_consent(mut self, value: bool) -> Self {
        self.no_consent = value;
        self
    }

    /// Binding names to compose into the child env. Each name must resolve unambiguously inside the
    /// selected scope. Only the named tools are resolved to a host leaf, so an unrelated tool in
    /// scope that ships no leaf for this host does not block the run. An empty list means "every
    /// binding in scope"; then every tool must resolve
    #[must_use]
    pub fn with_names(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.names = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.switch("isolate", self.isolate);
        argv.switch("clean", self.clean);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.flag("lazy-mode", &self.lazy_mode, Presence::Optional, &["never", "always"]);
        argv.switch("pinned", self.pinned);
        argv.switch("no-pinned", self.no_pinned);
        argv.flag("records-dir", &self.dir, Presence::Optional, &[]);
        argv.flag("records-name", &self.name, Presence::Optional, &[]);
        argv.flag("with", &self.with, Presence::Optional, &[]);
        argv.switch("consent", self.consent);
        argv.switch("no-consent", self.no_consent);
        argv.positional("names", &self.names, Presence::Optional, Hyphen::Refuse);
        argv.operand("argv", &self.argv, Presence::Required);
    }
}

/// The arguments of `ocx export`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportArgs {
    /// Where to write the export: a directory, or the archive file with --archive; created when
    /// absent
    output: PathBuf,
    /// Write one archive file instead of a directory
    archive: bool,
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Export only this platform; repeat for several. Defaults to every platform the lock records
    platforms: Vec<String>,
    /// Carry the signatures, `SBOMs` and attestations of each exported manifest (default)
    referrers: bool,
    /// Leave the signatures, `SBOMs` and attestations out; an offline import cannot verify them
    no_referrers: bool,
}

impl ExportArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(output: impl Into<PathBuf>) -> Self {
        Self {
            output: output.into(),
            archive: false,
            groups: Vec::new(),
            platforms: Vec::new(),
            referrers: false,
            no_referrers: false,
        }
    }

    /// Write one archive file instead of a directory
    #[must_use]
    pub fn with_archive(mut self, value: bool) -> Self {
        self.archive = value;
        self
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Export only this platform; repeat for several. Defaults to every platform the lock records
    #[must_use]
    pub fn with_platforms(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.platforms = value.into_iter().map(Into::into).collect();
        self
    }

    /// Carry the signatures, `SBOMs` and attestations of each exported manifest (default)
    #[must_use]
    pub fn with_referrers(mut self, value: bool) -> Self {
        self.referrers = value;
        self
    }

    /// Leave the signatures, `SBOMs` and attestations out; an offline import cannot verify them
    #[must_use]
    pub fn with_no_referrers(mut self, value: bool) -> Self {
        self.no_referrers = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("output", [&self.output], Presence::Required, &[]);
        argv.switch("archive", self.archive);
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("platform", &self.platforms, Presence::Optional, &[]);
        argv.switch("referrers", self.referrers);
        argv.switch("no-referrers", self.no_referrers);
    }
}

/// The arguments of `ocx import`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportArgs {
    /// The export directory (the one holding `ocx-export.json`, not its `index` or `blobs`
    /// subdirectory), or an archive file written with `--archive`
    input: PathBuf,
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Import only this platform; repeat for several. Defaults to the host platform
    platforms: Vec<String>,
}

impl ImportArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(input: impl Into<PathBuf>) -> Self {
        Self {
            input: input.into(),
            groups: Vec::new(),
            platforms: Vec::new(),
        }
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Import only this platform; repeat for several. Defaults to the host platform
    #[must_use]
    pub fn with_platforms(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.platforms = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("input", [&self.input], Presence::Required, Hyphen::Refuse);
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("platform", &self.platforms, Presence::Optional, &[]);
    }
}

/// The arguments of `ocx index catalog`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IndexCatalogArgs {
    /// List tags for each repository in the catalog
    with_tags: bool,
    /// Registries to list repositories from (defaults to `OCX_DEFAULT_REGISTRY`)
    registries: Vec<String>,
    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    verify: bool,
    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    no_verify: bool,
}

impl IndexCatalogArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// List tags for each repository in the catalog
    #[must_use]
    pub fn with_with_tags(mut self, value: bool) -> Self {
        self.with_tags = value;
        self
    }

    /// Registries to list repositories from (defaults to `OCX_DEFAULT_REGISTRY`)
    #[must_use]
    pub fn with_registries(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.registries = value.into_iter().map(Into::into).collect();
        self
    }

    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    #[must_use]
    pub fn with_verify(mut self, value: bool) -> Self {
        self.verify = value;
        self
    }

    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    #[must_use]
    pub fn with_no_verify(mut self, value: bool) -> Self {
        self.no_verify = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("with-tags", self.with_tags);
        argv.positional("registries", &self.registries, Presence::Optional, Hyphen::Refuse);
        argv.switch("verify", self.verify);
        argv.switch("no-verify", self.no_verify);
    }
}

/// The arguments of `ocx index list`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct IndexListArgs {
    /// Shows which platforms are available for each package. Uses the tag from the identifier, or
    /// `latest` if none specified
    platforms: bool,
    /// Lists unique variant names found in the tags
    variants: bool,
    /// Package identifiers to list the available versions for
    packages: Vec<String>,
    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    verify: bool,
    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    no_verify: bool,
}

impl IndexListArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            platforms: false,
            variants: false,
            packages: packages.into_iter().map(Into::into).collect(),
            verify: false,
            no_verify: false,
        }
    }

    /// Shows which platforms are available for each package. Uses the tag from the identifier, or
    /// `latest` if none specified
    #[must_use]
    pub fn with_platforms(mut self, value: bool) -> Self {
        self.platforms = value;
        self
    }

    /// Lists unique variant names found in the tags
    #[must_use]
    pub fn with_variants(mut self, value: bool) -> Self {
        self.variants = value;
        self
    }

    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    #[must_use]
    pub fn with_verify(mut self, value: bool) -> Self {
        self.verify = value;
        self
    }

    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    #[must_use]
    pub fn with_no_verify(mut self, value: bool) -> Self {
        self.no_verify = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("platforms", self.platforms);
        argv.switch("variants", self.variants);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
        argv.switch("verify", self.verify);
        argv.switch("no-verify", self.no_verify);
    }
}

/// The arguments of `ocx index regenerate`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexRegenerateArgs {
    /// Registries whose local catalog is rebuilt from the package roots on disk
    registries: Vec<String>,
}

impl IndexRegenerateArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(registries: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            registries: registries.into_iter().map(Into::into).collect(),
        }
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("registries", &self.registries, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx index sign`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexSignArgs {
    /// Registry the index serves, for example `ocx.sh`
    registry: String,
    /// Time from now until the signed catalog stops being trusted
    expires_in: Option<String>,
    /// Fulcio CA endpoint (the keyless certificate issuer)
    fulcio_url: Option<String>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Read the OIDC identity token from this file (highest precedence)
    identity_token_file: Option<PathBuf>,
    /// Read the OIDC identity token from stdin (second precedence)
    identity_token_stdin: Option<Secret>,
    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    no_tty: bool,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    rekor_upload: bool,
    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    no_rekor_upload: bool,
    /// Index directory holding `c/index.json`
    index_dir: PathBuf,
}

impl IndexSignArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(registry: impl Into<String>, index_dir: impl Into<PathBuf>) -> Self {
        Self {
            registry: registry.into(),
            expires_in: None,
            fulcio_url: None,
            rekor_url: None,
            identity_token_file: None,
            identity_token_stdin: None,
            no_tty: false,
            key: None,
            rekor_upload: false,
            no_rekor_upload: false,
            index_dir: index_dir.into(),
        }
    }

    /// Time from now until the signed catalog stops being trusted
    #[must_use]
    pub fn with_expires_in(mut self, value: impl Into<String>) -> Self {
        self.expires_in = Some(value.into());
        self
    }

    /// Fulcio CA endpoint (the keyless certificate issuer)
    #[must_use]
    pub fn with_fulcio_url(mut self, value: impl Into<String>) -> Self {
        self.fulcio_url = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Read the OIDC identity token from this file (highest precedence)
    #[must_use]
    pub fn with_identity_token_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.identity_token_file = Some(value.into());
        self
    }

    /// Read the OIDC identity token from stdin (second precedence)
    #[must_use]
    pub fn with_identity_token_stdin(mut self, value: Secret) -> Self {
        self.identity_token_stdin = Some(value);
        self
    }

    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    #[must_use]
    pub fn with_no_tty(mut self, value: bool) -> Self {
        self.no_tty = value;
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_rekor_upload(mut self, value: bool) -> Self {
        self.rekor_upload = value;
        self
    }

    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_no_rekor_upload(mut self, value: bool) -> Self {
        self.no_rekor_upload = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("registry", [&self.registry], Presence::Required, &[]);
        argv.flag("expires-in", &self.expires_in, Presence::Optional, &[]);
        argv.flag("fulcio-url", &self.fulcio_url, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.flag(
            "identity-token-file",
            &self.identity_token_file,
            Presence::Optional,
            &[],
        );
        argv.secret("identity-token-stdin", self.identity_token_stdin.as_ref());
        argv.switch("no-tty", self.no_tty);
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.switch("rekor-upload", self.rekor_upload);
        argv.switch("no-rekor-upload", self.no_rekor_upload);
        argv.positional("index_dir", [&self.index_dir], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx index sync`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexSyncArgs {
    /// Registries whose catalog names the packages to refresh
    registries: Vec<String>,
    /// Print the packages this would refresh and refresh none; nothing is written, not even
    /// `config.json`, and no `\[patches\]` sync runs
    dry_run: bool,
    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    verify: bool,
    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    no_verify: bool,
}

impl IndexSyncArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(registries: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            registries: registries.into_iter().map(Into::into).collect(),
            dry_run: false,
            verify: false,
            no_verify: false,
        }
    }

    /// Print the packages this would refresh and refresh none; nothing is written, not even
    /// `config.json`, and no `\[patches\]` sync runs
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    #[must_use]
    pub fn with_verify(mut self, value: bool) -> Self {
        self.verify = value;
        self
    }

    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    #[must_use]
    pub fn with_no_verify(mut self, value: bool) -> Self {
        self.no_verify = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("registries", &self.registries, Presence::Required, Hyphen::Refuse);
        argv.switch("dry-run", self.dry_run);
        argv.switch("verify", self.verify);
        argv.switch("no-verify", self.no_verify);
    }
}

/// The arguments of `ocx index update`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexUpdateArgs {
    /// Packages to refresh; a bare name resolves against the default registry
    packages: Vec<String>,
    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    verify: bool,
    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    no_verify: bool,
}

impl IndexUpdateArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            packages: packages.into_iter().map(Into::into).collect(),
            verify: false,
            no_verify: false,
        }
    }

    /// Check the signed index catalog even when `OCX_NO_VERIFY` is set
    #[must_use]
    pub fn with_verify(mut self, value: bool) -> Self {
        self.verify = value;
        self
    }

    /// Skip the signed index catalog check for this run \[env: `OCX_NO_VERIFY`\]
    #[must_use]
    pub fn with_no_verify(mut self, value: bool) -> Self {
        self.no_verify = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
        argv.switch("verify", self.verify);
        argv.switch("no-verify", self.no_verify);
    }
}

/// The arguments of `ocx init`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InitArgs {
    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    consent: bool,
    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    no_consent: bool,
}

impl InitArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    #[must_use]
    pub fn with_consent(mut self, value: bool) -> Self {
        self.consent = value;
        self
    }

    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    #[must_use]
    pub fn with_no_consent(mut self, value: bool) -> Self {
        self.no_consent = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("consent", self.consent);
        argv.switch("no-consent", self.no_consent);
    }
}

/// The arguments of `ocx inspect`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InspectArgs {
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Select this host's leaf and emit its metadata plus the OCI resolution chain
    resolve: bool,
    /// Compute each binding's dependency closure from metadata alone, without installing
    closure: bool,
    /// Binding names to inspect; defaults to every binding in the selected groups
    names: Vec<String>,
}

impl InspectArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Select this host's leaf and emit its metadata plus the OCI resolution chain
    #[must_use]
    pub fn with_resolve(mut self, value: bool) -> Self {
        self.resolve = value;
        self
    }

    /// Compute each binding's dependency closure from metadata alone, without installing
    #[must_use]
    pub fn with_closure(mut self, value: bool) -> Self {
        self.closure = value;
        self
    }

    /// Binding names to inspect; defaults to every binding in the selected groups
    #[must_use]
    pub fn with_names(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.names = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.switch("resolve", self.resolve);
        argv.switch("closure", self.closure);
        argv.positional("names", &self.names, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx launcher exec`.
#[derive(Clone, Debug, PartialEq)]
pub struct LauncherExecArgs {
    /// Absolute path to the installed package root (the directory containing `metadata.json`).
    /// Baked into the launcher at install time
    package_root: PathBuf,
    /// The launcher's own filename (argv0 passed after `--`), used to identify which entrypoint to
    /// dispatch
    argv: Vec<String>,
}

impl LauncherExecArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(package_root: impl Into<PathBuf>, argv: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            package_root: package_root.into(),
            argv: argv.into_iter().map(Into::into).collect(),
        }
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("package_root", [&self.package_root], Presence::Required, Hyphen::Refuse);
        argv.operand("argv", &self.argv, Presence::Required);
    }
}

/// The arguments of `ocx launcher shim`.
#[derive(Clone, Debug, PartialEq)]
pub struct LauncherShimArgs {
    /// Show progress while a deferred package downloads on first use \[env: `OCX_LAZY_REPORT`\]
    lazy_report: Option<String>,
    /// Pinned identifier of the deferred tool, baked into the shim
    identifier: String,
    /// The shim's own filename (argv0 passed after `--`), then the user's arguments. The filename
    /// selects which of the tool's declared names was invoked
    argv: Vec<String>,
}

impl LauncherShimArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>, argv: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            lazy_report: None,
            identifier: identifier.into(),
            argv: argv.into_iter().map(Into::into).collect(),
        }
    }

    /// Show progress while a deferred package downloads on first use \[env: `OCX_LAZY_REPORT`\]
    #[must_use]
    pub fn with_lazy_report(mut self, value: impl Into<String>) -> Self {
        self.lazy_report = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag(
            "lazy-report",
            &self.lazy_report,
            Presence::Optional,
            &["silent", "progress"],
        );
        argv.positional("identifier", [&self.identifier], Presence::Required, Hyphen::Refuse);
        argv.operand("argv", &self.argv, Presence::Required);
    }
}

/// The arguments of `ocx lock`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct LockArgs {
    /// Verify `ocx.lock` is current relative to `ocx.toml` and exit
    check: bool,
    /// Materialize resolved packages into the object store, installing on a local miss
    pull: bool,
    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    no_pull: bool,
    /// Also delete each package this command unlinks, when nothing else references it
    purge: bool,
    /// Leave unlinked packages on disk for `ocx clean`. The default
    no_purge: bool,
    /// Target platform to resolve packages against
    platform: Option<String>,
}

impl LockArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Verify `ocx.lock` is current relative to `ocx.toml` and exit
    #[must_use]
    pub fn with_check(mut self, value: bool) -> Self {
        self.check = value;
        self
    }

    /// Materialize resolved packages into the object store, installing on a local miss
    #[must_use]
    pub fn with_pull(mut self, value: bool) -> Self {
        self.pull = value;
        self
    }

    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    #[must_use]
    pub fn with_no_pull(mut self, value: bool) -> Self {
        self.no_pull = value;
        self
    }

    /// Also delete each package this command unlinks, when nothing else references it
    #[must_use]
    pub fn with_purge(mut self, value: bool) -> Self {
        self.purge = value;
        self
    }

    /// Leave unlinked packages on disk for `ocx clean`. The default
    #[must_use]
    pub fn with_no_purge(mut self, value: bool) -> Self {
        self.no_purge = value;
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("check", self.check);
        argv.switch("pull", self.pull);
        argv.switch("no-pull", self.no_pull);
        argv.switch("purge", self.purge);
        argv.switch("no-purge", self.no_purge);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
    }
}

/// The arguments of `ocx login`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoginArgs {
    /// Username for the registry. Prompted when omitted on a TTY
    username: Option<String>,
    /// Read password/token from stdin. Required in non-interactive contexts
    password_stdin: Option<Secret>,
    /// Allow plaintext fallback to `~/.docker/config.json` `auths` when no native helper is
    /// configured. Default: refuse, exit `ConfigError(78)` with install hint
    allow_insecure_store: bool,
    /// Probe the registry with the credentials before storing them (default)
    probe: bool,
    /// Store the credentials without probing the registry
    no_probe: bool,
    /// Registry hostname (e.g. `ghcr.io`, `registry.example.com`). Optional - falls back to
    /// `OCX_DEFAULT_REGISTRY`
    registry: Option<String>,
}

impl LoginArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Username for the registry. Prompted when omitted on a TTY
    #[must_use]
    pub fn with_username(mut self, value: impl Into<String>) -> Self {
        self.username = Some(value.into());
        self
    }

    /// Read password/token from stdin. Required in non-interactive contexts
    #[must_use]
    pub fn with_password_stdin(mut self, value: Secret) -> Self {
        self.password_stdin = Some(value);
        self
    }

    /// Allow plaintext fallback to `~/.docker/config.json` `auths` when no native helper is
    /// configured. Default: refuse, exit `ConfigError(78)` with install hint
    #[must_use]
    pub fn with_allow_insecure_store(mut self, value: bool) -> Self {
        self.allow_insecure_store = value;
        self
    }

    /// Probe the registry with the credentials before storing them (default)
    #[must_use]
    pub fn with_probe(mut self, value: bool) -> Self {
        self.probe = value;
        self
    }

    /// Store the credentials without probing the registry
    #[must_use]
    pub fn with_no_probe(mut self, value: bool) -> Self {
        self.no_probe = value;
        self
    }

    /// Registry hostname (e.g. `ghcr.io`, `registry.example.com`). Optional - falls back to
    /// `OCX_DEFAULT_REGISTRY`
    #[must_use]
    pub fn with_registry(mut self, value: impl Into<String>) -> Self {
        self.registry = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("username", &self.username, Presence::Optional, &[]);
        argv.secret("password-stdin", self.password_stdin.as_ref());
        argv.switch("allow-insecure-store", self.allow_insecure_store);
        argv.switch("probe", self.probe);
        argv.switch("no-probe", self.no_probe);
        argv.positional("registry", &self.registry, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx logout`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogoutArgs {
    /// Registry hostname (e.g. `ghcr.io`). Optional - falls back to `OCX_DEFAULT_REGISTRY`
    registry: Option<String>,
}

impl LogoutArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registry hostname (e.g. `ghcr.io`). Optional - falls back to `OCX_DEFAULT_REGISTRY`
    #[must_use]
    pub fn with_registry(mut self, value: impl Into<String>) -> Self {
        self.registry = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("registry", &self.registry, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package announce`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageAnnounceArgs {
    /// Package to announce, as `<namespace>/<package>` (e.g. `acme/widget`)
    package: String,
    /// Replace the curated tag set with this comma-separated list. A currently-committed tag that
    /// is not named here is dropped. So is a reserved tag named here: an `__ocx` tag (the keep tag
    /// included) or a legacy `sha256.<hex>` one is not a version, so the run still succeeds and
    /// reports the drops
    tags: Vec<String>,
    /// Add, update or remove the tags listed in this file: a listed tag the registry no longer has
    /// is removed from the index. Rows the file does not list are left as they are
    tags_file: Option<PathBuf>,
    /// Add every version tag (and `latest`) the registry holds; remove ephemeral rows whose tag is
    /// gone, and report durable ones
    tags_from_registry: bool,
    /// Re-observe every committed tag; remove ephemeral rows whose tag is gone, and report durable
    /// ones
    refresh: bool,
    /// Mark the tags this run adds as removable without review
    ephemeral: bool,
    /// Index repository the request targets, as `\[HOST/\]NAMESPACE/PROJECT`
    index_repo: Option<String>,
    /// Which forge hosts the index repository
    forge: Option<String>,
    /// How the request is written
    transport: Option<String>,
    /// Open (or update) the request from this fork, as `\[HOST/\]NAMESPACE/PROJECT`
    fork: Option<String>,
    /// Write the rendered index entry under this directory instead of opening a request. Works
    /// without a credential
    output: Option<PathBuf>,
    /// Mark a tag as yanked. Repeat for multiple tags. Requires `--yank-reason`; only applies to a
    /// tag already in the curated set
    yank: Vec<String>,
    /// Clear the yanked marker from a tag. Repeat for multiple tags
    unyank: Vec<String>,
    /// Reason recorded on every tag named by `--yank` in this run
    yank_reason: Option<String>,
}

impl PackageAnnounceArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(package: impl Into<String>) -> Self {
        Self {
            package: package.into(),
            tags: Vec::new(),
            tags_file: None,
            tags_from_registry: false,
            refresh: false,
            ephemeral: false,
            index_repo: None,
            forge: None,
            transport: None,
            fork: None,
            output: None,
            yank: Vec::new(),
            unyank: Vec::new(),
            yank_reason: None,
        }
    }

    /// Replace the curated tag set with this comma-separated list. A currently-committed tag that
    /// is not named here is dropped. So is a reserved tag named here: an `__ocx` tag (the keep tag
    /// included) or a legacy `sha256.<hex>` one is not a version, so the run still succeeds and
    /// reports the drops
    #[must_use]
    pub fn with_tags(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tags = value.into_iter().map(Into::into).collect();
        self
    }

    /// Add, update or remove the tags listed in this file: a listed tag the registry no longer has
    /// is removed from the index. Rows the file does not list are left as they are
    #[must_use]
    pub fn with_tags_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.tags_file = Some(value.into());
        self
    }

    /// Add every version tag (and `latest`) the registry holds; remove ephemeral rows whose tag is
    /// gone, and report durable ones
    #[must_use]
    pub fn with_tags_from_registry(mut self, value: bool) -> Self {
        self.tags_from_registry = value;
        self
    }

    /// Re-observe every committed tag; remove ephemeral rows whose tag is gone, and report durable
    /// ones
    #[must_use]
    pub fn with_refresh(mut self, value: bool) -> Self {
        self.refresh = value;
        self
    }

    /// Mark the tags this run adds as removable without review
    #[must_use]
    pub fn with_ephemeral(mut self, value: bool) -> Self {
        self.ephemeral = value;
        self
    }

    /// Index repository the request targets, as `\[HOST/\]NAMESPACE/PROJECT`
    #[must_use]
    pub fn with_index_repo(mut self, value: impl Into<String>) -> Self {
        self.index_repo = Some(value.into());
        self
    }

    /// Which forge hosts the index repository
    #[must_use]
    pub fn with_forge(mut self, value: impl Into<String>) -> Self {
        self.forge = Some(value.into());
        self
    }

    /// How the request is written
    #[must_use]
    pub fn with_transport(mut self, value: impl Into<String>) -> Self {
        self.transport = Some(value.into());
        self
    }

    /// Open (or update) the request from this fork, as `\[HOST/\]NAMESPACE/PROJECT`
    #[must_use]
    pub fn with_fork(mut self, value: impl Into<String>) -> Self {
        self.fork = Some(value.into());
        self
    }

    /// Write the rendered index entry under this directory instead of opening a request. Works
    /// without a credential
    #[must_use]
    pub fn with_output(mut self, value: impl Into<PathBuf>) -> Self {
        self.output = Some(value.into());
        self
    }

    /// Mark a tag as yanked. Repeat for multiple tags. Requires `--yank-reason`; only applies to a
    /// tag already in the curated set
    #[must_use]
    pub fn with_yank(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.yank = value.into_iter().map(Into::into).collect();
        self
    }

    /// Clear the yanked marker from a tag. Repeat for multiple tags
    #[must_use]
    pub fn with_unyank(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.unyank = value.into_iter().map(Into::into).collect();
        self
    }

    /// Reason recorded on every tag named by `--yank` in this run
    #[must_use]
    pub fn with_yank_reason(mut self, value: impl Into<String>) -> Self {
        self.yank_reason = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("package", [&self.package], Presence::Required, Hyphen::Refuse);
        argv.flag("tags", &self.tags, Presence::Optional, &[]);
        argv.flag("tags-file", &self.tags_file, Presence::Optional, &[]);
        argv.switch("tags-from-registry", self.tags_from_registry);
        argv.switch("refresh", self.refresh);
        argv.switch("ephemeral", self.ephemeral);
        argv.flag("index-repo", &self.index_repo, Presence::Optional, &[]);
        argv.flag("forge", &self.forge, Presence::Optional, &["github", "gitlab"]);
        argv.flag("transport", &self.transport, Presence::Optional, &["api", "git"]);
        argv.flag("fork", &self.fork, Presence::Optional, &[]);
        argv.flag("output", &self.output, Presence::Optional, &[]);
        argv.flag("yank", &self.yank, Presence::Optional, &[]);
        argv.flag("unyank", &self.unyank, Presence::Optional, &[]);
        argv.flag("yank-reason", &self.yank_reason, Presence::Optional, &[]);
    }
}

/// The arguments of `ocx package attest`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageAttestArgs {
    /// Narrow into one platform of an image index
    platform: Option<String>,
    /// Predicate document to attach (JSON), no larger than 15 `MiB`; on Unix a symlink at PATH is
    /// refused
    predicate: PathBuf,
    /// Predicate type: an alias (cyclonedx, spdx, spdxjson, slsaprovenance1, link, vuln, openvex,
    /// custom) or a full URI. `custom` wraps the predicate in cosign's `Data/Timestamp` envelope;
    /// `slsaprovenance` and `slsaprovenance02` exit 64, so pass `slsaprovenance1`
    predicate_type: String,
    /// Fulcio CA endpoint (the keyless certificate issuer)
    fulcio_url: Option<String>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Read the OIDC identity token from this file (highest precedence)
    identity_token_file: Option<PathBuf>,
    /// Read the OIDC identity token from stdin (second precedence)
    identity_token_stdin: Option<Secret>,
    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    no_tty: bool,
    /// Bypass the referrers-capability cache for this invocation
    no_cache: bool,
    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    signature_format: Option<String>,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    rekor_upload: bool,
    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    no_rekor_upload: bool,
    /// Tags to sweep. Repeatable, and accepts a comma-separated list
    tags: Vec<String>,
    /// Read tags from a file, one per line or comma-separated
    tags_file: Option<PathBuf>,
    /// Package identifier to attest (`registry/repo:tag\[@digest\]`)
    identifier: String,
}

impl PackageAttestArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(
        predicate: impl Into<PathBuf>,
        predicate_type: impl Into<String>,
        identifier: impl Into<String>,
    ) -> Self {
        Self {
            platform: None,
            predicate: predicate.into(),
            predicate_type: predicate_type.into(),
            fulcio_url: None,
            rekor_url: None,
            identity_token_file: None,
            identity_token_stdin: None,
            no_tty: false,
            no_cache: false,
            signature_format: None,
            key: None,
            rekor_upload: false,
            no_rekor_upload: false,
            tags: Vec::new(),
            tags_file: None,
            identifier: identifier.into(),
        }
    }

    /// Narrow into one platform of an image index
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Fulcio CA endpoint (the keyless certificate issuer)
    #[must_use]
    pub fn with_fulcio_url(mut self, value: impl Into<String>) -> Self {
        self.fulcio_url = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Read the OIDC identity token from this file (highest precedence)
    #[must_use]
    pub fn with_identity_token_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.identity_token_file = Some(value.into());
        self
    }

    /// Read the OIDC identity token from stdin (second precedence)
    #[must_use]
    pub fn with_identity_token_stdin(mut self, value: Secret) -> Self {
        self.identity_token_stdin = Some(value);
        self
    }

    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    #[must_use]
    pub fn with_no_tty(mut self, value: bool) -> Self {
        self.no_tty = value;
        self
    }

    /// Bypass the referrers-capability cache for this invocation
    #[must_use]
    pub fn with_no_cache(mut self, value: bool) -> Self {
        self.no_cache = value;
        self
    }

    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    #[must_use]
    pub fn with_signature_format(mut self, value: impl Into<String>) -> Self {
        self.signature_format = Some(value.into());
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_rekor_upload(mut self, value: bool) -> Self {
        self.rekor_upload = value;
        self
    }

    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_no_rekor_upload(mut self, value: bool) -> Self {
        self.no_rekor_upload = value;
        self
    }

    /// Tags to sweep. Repeatable, and accepts a comma-separated list
    #[must_use]
    pub fn with_tags(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tags = value.into_iter().map(Into::into).collect();
        self
    }

    /// Read tags from a file, one per line or comma-separated
    #[must_use]
    pub fn with_tags_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.tags_file = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("predicate", [&self.predicate], Presence::Required, &[]);
        argv.flag("type", [&self.predicate_type], Presence::Required, &[]);
        argv.flag("fulcio-url", &self.fulcio_url, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.flag(
            "identity-token-file",
            &self.identity_token_file,
            Presence::Optional,
            &[],
        );
        argv.secret("identity-token-stdin", self.identity_token_stdin.as_ref());
        argv.switch("no-tty", self.no_tty);
        argv.switch("no-cache", self.no_cache);
        argv.flag(
            "signature-format",
            &self.signature_format,
            Presence::Optional,
            &["bundle", "simplesigning", "both"],
        );
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.switch("rekor-upload", self.rekor_upload);
        argv.switch("no-rekor-upload", self.no_rekor_upload);
        argv.flag("tags", &self.tags, Presence::Optional, &[]);
        argv.flag("tags-file", &self.tags_file, Presence::Optional, &[]);
        argv.positional("identifier", [&self.identifier], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package cascade check`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageCascadeCheckArgs {
    /// Packages to audit
    packages: Vec<String>,
}

impl PackageCascadeCheckArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package cascade repair`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageCascadeRepairArgs {
    /// Compute and print the same plan without writing anything
    dry_run: bool,
    /// Append the rolling tags this run moved or created to this file, one per line, for `ocx
    /// package announce --tags-file`. Creates the file if absent and keeps the tags already in it.
    /// Takes one package per run, since the file names no package and `announce` publishes it
    /// against one.
    tags_file: Option<PathBuf>,
    /// Packages to repair
    packages: Vec<String>,
}

impl PackageCascadeRepairArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            dry_run: false,
            tags_file: None,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Compute and print the same plan without writing anything
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Append the rolling tags this run moved or created to this file, one per line, for `ocx
    /// package announce --tags-file`. Creates the file if absent and keeps the tags already in it.
    /// Takes one package per run, since the file names no package and `announce` publishes it
    /// against one.
    #[must_use]
    pub fn with_tags_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.tags_file = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("dry-run", self.dry_run);
        argv.flag("tags-file", &self.tags_file, Presence::Optional, &[]);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package claim`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageClaimArgs {
    /// Index repository the request targets, as `\[HOST/\]NAMESPACE/PROJECT`
    index_repo: Option<String>,
    /// Which forge hosts the index repository
    forge: Option<String>,
    /// How the request is written
    transport: Option<String>,
    /// Open (or update) the request from this fork, as `\[HOST/\]NAMESPACE/PROJECT`
    fork: Option<String>,
    /// Write the rendered index entry under this directory instead of opening a request. Works
    /// without a credential
    output: Option<PathBuf>,
    /// The physical OCI repository the package's bytes live in, as `oci://HOST/PATH`
    repository: String,
    /// An owner of the package, as `LOGIN` or `LOGIN:ID`. Repeat for several, in the order they
    /// should be recorded
    owner: Vec<String>,
    /// The upstream organization this package mirrors or repackages
    upstream_org: Option<String>,
    /// The upstream project's repository URL, as an absolute `http` or `https` URL carrying no
    /// embedded credentials
    upstream_repository_url: Option<String>,
    /// A disclaimer recorded on the index entry, for a package that is not operated by the upstream
    /// project
    upstream_disclaimer: Option<String>,
    /// Namespace and package to claim, as `<namespace>/<package>` (e.g. `acme/widget`)
    package: String,
}

impl PackageClaimArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(repository: impl Into<String>, package: impl Into<String>) -> Self {
        Self {
            index_repo: None,
            forge: None,
            transport: None,
            fork: None,
            output: None,
            repository: repository.into(),
            owner: Vec::new(),
            upstream_org: None,
            upstream_repository_url: None,
            upstream_disclaimer: None,
            package: package.into(),
        }
    }

    /// Index repository the request targets, as `\[HOST/\]NAMESPACE/PROJECT`
    #[must_use]
    pub fn with_index_repo(mut self, value: impl Into<String>) -> Self {
        self.index_repo = Some(value.into());
        self
    }

    /// Which forge hosts the index repository
    #[must_use]
    pub fn with_forge(mut self, value: impl Into<String>) -> Self {
        self.forge = Some(value.into());
        self
    }

    /// How the request is written
    #[must_use]
    pub fn with_transport(mut self, value: impl Into<String>) -> Self {
        self.transport = Some(value.into());
        self
    }

    /// Open (or update) the request from this fork, as `\[HOST/\]NAMESPACE/PROJECT`
    #[must_use]
    pub fn with_fork(mut self, value: impl Into<String>) -> Self {
        self.fork = Some(value.into());
        self
    }

    /// Write the rendered index entry under this directory instead of opening a request. Works
    /// without a credential
    #[must_use]
    pub fn with_output(mut self, value: impl Into<PathBuf>) -> Self {
        self.output = Some(value.into());
        self
    }

    /// An owner of the package, as `LOGIN` or `LOGIN:ID`. Repeat for several, in the order they
    /// should be recorded
    #[must_use]
    pub fn with_owner(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.owner = value.into_iter().map(Into::into).collect();
        self
    }

    /// The upstream organization this package mirrors or repackages
    #[must_use]
    pub fn with_upstream_org(mut self, value: impl Into<String>) -> Self {
        self.upstream_org = Some(value.into());
        self
    }

    /// The upstream project's repository URL, as an absolute `http` or `https` URL carrying no
    /// embedded credentials
    #[must_use]
    pub fn with_upstream_repository_url(mut self, value: impl Into<String>) -> Self {
        self.upstream_repository_url = Some(value.into());
        self
    }

    /// A disclaimer recorded on the index entry, for a package that is not operated by the upstream
    /// project
    #[must_use]
    pub fn with_upstream_disclaimer(mut self, value: impl Into<String>) -> Self {
        self.upstream_disclaimer = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("index-repo", &self.index_repo, Presence::Optional, &[]);
        argv.flag("forge", &self.forge, Presence::Optional, &["github", "gitlab"]);
        argv.flag("transport", &self.transport, Presence::Optional, &["api", "git"]);
        argv.flag("fork", &self.fork, Presence::Optional, &[]);
        argv.flag("output", &self.output, Presence::Optional, &[]);
        argv.flag("repository", [&self.repository], Presence::Required, &[]);
        argv.flag("owner", &self.owner, Presence::Optional, &[]);
        argv.flag("upstream-org", &self.upstream_org, Presence::Optional, &[]);
        argv.flag(
            "upstream-repository-url",
            &self.upstream_repository_url,
            Presence::Optional,
            &[],
        );
        argv.flag(
            "upstream-disclaimer",
            &self.upstream_disclaimer,
            Presence::Optional,
            &[],
        );
        argv.positional("package", [&self.package], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package copy`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageCopyArgs {
    /// Rewrite only the registry host, keeping the repository path and tag. Conflicts with
    /// `--identifier`
    to: Option<String>,
    /// Full target reference, when the repository path or tag changes too; required when SOURCE
    /// names a digest. Conflicts with `--to`
    identifier: Option<String>,
    /// Platform to copy. Repeatable
    platform: Vec<String>,
    /// Recompute the rolling tags (`1.4`, `1`, `latest`) at the target
    cascade: bool,
    /// Write a `__ocx.keep.sha256-<hex>` tag for each platform manifest published (default)
    keep_tag: bool,
    /// Skip the keep tag
    no_keep_tag: bool,
    /// Carry the signatures, `SBOMs` and attestations anchored to each manifest (default)
    referrers: bool,
    /// Leave the signatures, `SBOMs` and attestations behind
    no_referrers: bool,
    /// Also copy the repository description (`__ocx.desc`): README and logo
    with_description: bool,
    /// Record an OCI annotation on the target's image index. Repeatable
    annotation: Vec<String>,
    /// Report what would be copied and write nothing. The cascade and keep-tag moves are not
    /// computed, so those report fields stay empty
    dry_run: bool,
    /// Package to copy: `registry/repository:tag` or `registry/repository@sha256:...`
    source: String,
}

impl PackageCopyArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(source: impl Into<String>) -> Self {
        Self {
            to: None,
            identifier: None,
            platform: Vec::new(),
            cascade: false,
            keep_tag: false,
            no_keep_tag: false,
            referrers: false,
            no_referrers: false,
            with_description: false,
            annotation: Vec::new(),
            dry_run: false,
            source: source.into(),
        }
    }

    /// Rewrite only the registry host, keeping the repository path and tag. Conflicts with
    /// `--identifier`
    #[must_use]
    pub fn with_to(mut self, value: impl Into<String>) -> Self {
        self.to = Some(value.into());
        self
    }

    /// Full target reference, when the repository path or tag changes too; required when SOURCE
    /// names a digest. Conflicts with `--to`
    #[must_use]
    pub fn with_identifier(mut self, value: impl Into<String>) -> Self {
        self.identifier = Some(value.into());
        self
    }

    /// Platform to copy. Repeatable
    #[must_use]
    pub fn with_platform(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.platform = value.into_iter().map(Into::into).collect();
        self
    }

    /// Recompute the rolling tags (`1.4`, `1`, `latest`) at the target
    #[must_use]
    pub fn with_cascade(mut self, value: bool) -> Self {
        self.cascade = value;
        self
    }

    /// Write a `__ocx.keep.sha256-<hex>` tag for each platform manifest published (default)
    #[must_use]
    pub fn with_keep_tag(mut self, value: bool) -> Self {
        self.keep_tag = value;
        self
    }

    /// Skip the keep tag
    #[must_use]
    pub fn with_no_keep_tag(mut self, value: bool) -> Self {
        self.no_keep_tag = value;
        self
    }

    /// Carry the signatures, `SBOMs` and attestations anchored to each manifest (default)
    #[must_use]
    pub fn with_referrers(mut self, value: bool) -> Self {
        self.referrers = value;
        self
    }

    /// Leave the signatures, `SBOMs` and attestations behind
    #[must_use]
    pub fn with_no_referrers(mut self, value: bool) -> Self {
        self.no_referrers = value;
        self
    }

    /// Also copy the repository description (`__ocx.desc`): README and logo
    #[must_use]
    pub fn with_with_description(mut self, value: bool) -> Self {
        self.with_description = value;
        self
    }

    /// Record an OCI annotation on the target's image index. Repeatable
    #[must_use]
    pub fn with_annotation(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.annotation = value.into_iter().map(Into::into).collect();
        self
    }

    /// Report what would be copied and write nothing. The cascade and keep-tag moves are not
    /// computed, so those report fields stay empty
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("to", &self.to, Presence::Optional, &[]);
        argv.flag("identifier", &self.identifier, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("cascade", self.cascade);
        argv.switch("keep-tag", self.keep_tag);
        argv.switch("no-keep-tag", self.no_keep_tag);
        argv.switch("referrers", self.referrers);
        argv.switch("no-referrers", self.no_referrers);
        argv.switch("with-description", self.with_description);
        argv.flag("annotation", &self.annotation, Presence::Optional, &[]);
        argv.switch("dry-run", self.dry_run);
        argv.positional("source", [&self.source], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package create`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageCreateArgs {
    /// Path to the package to bundle
    path: PathBuf,
    /// Identifier the bundle will be published under (e.g. `repo:2.0.0`)
    identifier: Option<String>,
    /// Platform of the package content (e.g. `linux/amd64`, or `any` for platform-agnostic content)
    platform: Option<String>,
    /// Output file or directory, if a directory is provided the filename will be inferred
    output: Option<PathBuf>,
    /// Force overwrite of output file if it already exists
    force: bool,
    /// Path to a `metadata.json` file to validate, resolve, and write alongside the output bundle
    metadata: Option<PathBuf>,
    /// Compression level to use for the package bundle
    compression_level: Option<String>,
    /// Number of compression threads (0 = auto-detect, 1 = single-threaded)
    threads: Option<i64>,
    /// Scan the content tree for executables the package puts on `PATH`, verifying a declared
    /// `binaries` claim or filling an absent one
    bin_scan: bool,
    /// Skip the executable scan; the `binaries` field passes through unchanged, whether declared or
    /// absent
    no_bin_scan: bool,
    /// Skip the libc check on the packaged binaries
    no_libc_lint: bool,
    /// Treat PATH as an archive (tar family or zip) and bundle its contents
    extract: bool,
    /// Drop the leading N path components of every extracted entry
    strip_components: Option<i64>,
}

impl PackageCreateArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            identifier: None,
            platform: None,
            output: None,
            force: false,
            metadata: None,
            compression_level: None,
            threads: None,
            bin_scan: false,
            no_bin_scan: false,
            no_libc_lint: false,
            extract: false,
            strip_components: None,
        }
    }

    /// Identifier the bundle will be published under (e.g. `repo:2.0.0`)
    #[must_use]
    pub fn with_identifier(mut self, value: impl Into<String>) -> Self {
        self.identifier = Some(value.into());
        self
    }

    /// Platform of the package content (e.g. `linux/amd64`, or `any` for platform-agnostic content)
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Output file or directory, if a directory is provided the filename will be inferred
    #[must_use]
    pub fn with_output(mut self, value: impl Into<PathBuf>) -> Self {
        self.output = Some(value.into());
        self
    }

    /// Force overwrite of output file if it already exists
    #[must_use]
    pub fn with_force(mut self, value: bool) -> Self {
        self.force = value;
        self
    }

    /// Path to a `metadata.json` file to validate, resolve, and write alongside the output bundle
    #[must_use]
    pub fn with_metadata(mut self, value: impl Into<PathBuf>) -> Self {
        self.metadata = Some(value.into());
        self
    }

    /// Compression level to use for the package bundle
    #[must_use]
    pub fn with_compression_level(mut self, value: impl Into<String>) -> Self {
        self.compression_level = Some(value.into());
        self
    }

    /// Number of compression threads (0 = auto-detect, 1 = single-threaded)
    #[must_use]
    pub fn with_threads(mut self, value: i64) -> Self {
        self.threads = Some(value);
        self
    }

    /// Scan the content tree for executables the package puts on `PATH`, verifying a declared
    /// `binaries` claim or filling an absent one
    #[must_use]
    pub fn with_bin_scan(mut self, value: bool) -> Self {
        self.bin_scan = value;
        self
    }

    /// Skip the executable scan; the `binaries` field passes through unchanged, whether declared or
    /// absent
    #[must_use]
    pub fn with_no_bin_scan(mut self, value: bool) -> Self {
        self.no_bin_scan = value;
        self
    }

    /// Skip the libc check on the packaged binaries
    #[must_use]
    pub fn with_no_libc_lint(mut self, value: bool) -> Self {
        self.no_libc_lint = value;
        self
    }

    /// Treat PATH as an archive (tar family or zip) and bundle its contents
    #[must_use]
    pub fn with_extract(mut self, value: bool) -> Self {
        self.extract = value;
        self
    }

    /// Drop the leading N path components of every extracted entry
    #[must_use]
    pub fn with_strip_components(mut self, value: i64) -> Self {
        self.strip_components = Some(value);
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("path", [&self.path], Presence::Required, Hyphen::Refuse);
        argv.flag("identifier", &self.identifier, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("output", &self.output, Presence::Optional, &[]);
        argv.switch("force", self.force);
        argv.flag("metadata", &self.metadata, Presence::Optional, &[]);
        argv.flag(
            "compression-level",
            &self.compression_level,
            Presence::Optional,
            &["fast", "best", "default"],
        );
        argv.flag(
            "threads",
            self.threads.map(|number| number.to_string()),
            Presence::Optional,
            &[],
        );
        argv.switch("bin-scan", self.bin_scan);
        argv.switch("no-bin-scan", self.no_bin_scan);
        argv.switch("no-libc-lint", self.no_libc_lint);
        argv.switch("extract", self.extract);
        argv.flag(
            "strip-components",
            self.strip_components.map(|number| number.to_string()),
            Presence::Optional,
            &[],
        );
    }
}

/// The arguments of `ocx package deps`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageDepsArgs {
    /// Expose the package's full dep set, including private (self-only) edges. Affects `--flat`.
    /// See `ocx exec --help` for the full surface semantics
    self_view: bool,
    /// Show the flattened evaluation order instead of the tree
    flat: bool,
    /// Explain why a dependency is pulled in (matches by registry and repository; tag is ignored)
    why: Option<String>,
    /// Limit tree depth (default: unlimited). Only applies to tree view
    depth: Option<i64>,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Package identifiers to inspect
    packages: Vec<String>,
}

impl PackageDepsArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            self_view: false,
            flat: false,
            why: None,
            depth: None,
            platform: None,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Expose the package's full dep set, including private (self-only) edges. Affects `--flat`.
    /// See `ocx exec --help` for the full surface semantics
    #[must_use]
    pub fn with_self_view(mut self, value: bool) -> Self {
        self.self_view = value;
        self
    }

    /// Show the flattened evaluation order instead of the tree
    #[must_use]
    pub fn with_flat(mut self, value: bool) -> Self {
        self.flat = value;
        self
    }

    /// Explain why a dependency is pulled in (matches by registry and repository; tag is ignored)
    #[must_use]
    pub fn with_why(mut self, value: impl Into<String>) -> Self {
        self.why = Some(value.into());
        self
    }

    /// Limit tree depth (default: unlimited). Only applies to tree view
    #[must_use]
    pub fn with_depth(mut self, value: i64) -> Self {
        self.depth = Some(value);
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("self", self.self_view);
        argv.switch("flat", self.flat);
        argv.flag("why", &self.why, Presence::Optional, &[]);
        argv.flag(
            "depth",
            self.depth.map(|number| number.to_string()),
            Presence::Optional,
            &[],
        );
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package description pull`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageDescriptionPullArgs {
    /// Save the README to this file or directory (single package only)
    save_readme: Option<PathBuf>,
    /// Save the logo to this file or directory (single package only)
    save_logo: Option<PathBuf>,
    /// Package repositories to query
    packages: Vec<String>,
}

impl PackageDescriptionPullArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            save_readme: None,
            save_logo: None,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Save the README to this file or directory (single package only)
    #[must_use]
    pub fn with_save_readme(mut self, value: impl Into<PathBuf>) -> Self {
        self.save_readme = Some(value.into());
        self
    }

    /// Save the logo to this file or directory (single package only)
    #[must_use]
    pub fn with_save_logo(mut self, value: impl Into<PathBuf>) -> Self {
        self.save_logo = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("save-readme", &self.save_readme, Presence::Optional, &[]);
        argv.flag("save-logo", &self.save_logo, Presence::Optional, &[]);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package description push`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageDescriptionPushArgs {
    /// Copy the whole description from another package repository; a source with no description or
    /// no repository exits 79 and leaves the target untouched
    from: Option<String>,
    /// Path to the README markdown file; required on the first push to a repository with no
    /// description
    readme: Option<PathBuf>,
    /// Path to an optional logo image (PNG or SVG); bytes that do not match the extension exit 65
    /// and leave the published description untouched
    logo: Option<PathBuf>,
    /// Short title for catalog display (sets org.opencontainers.image.title)
    title: Option<String>,
    /// One-line summary for catalog display (sets org.opencontainers.image.description)
    description: Option<String>,
    /// Comma-separated search keywords (sets sh.ocx.keywords)
    keywords: Option<String>,
    /// The package repository. Tag is ignored; always pushes to __ocx.desc
    identifier: String,
}

impl PackageDescriptionPushArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>) -> Self {
        Self {
            from: None,
            readme: None,
            logo: None,
            title: None,
            description: None,
            keywords: None,
            identifier: identifier.into(),
        }
    }

    /// Copy the whole description from another package repository; a source with no description or
    /// no repository exits 79 and leaves the target untouched
    #[must_use]
    pub fn with_from(mut self, value: impl Into<String>) -> Self {
        self.from = Some(value.into());
        self
    }

    /// Path to the README markdown file; required on the first push to a repository with no
    /// description
    #[must_use]
    pub fn with_readme(mut self, value: impl Into<PathBuf>) -> Self {
        self.readme = Some(value.into());
        self
    }

    /// Path to an optional logo image (PNG or SVG); bytes that do not match the extension exit 65
    /// and leave the published description untouched
    #[must_use]
    pub fn with_logo(mut self, value: impl Into<PathBuf>) -> Self {
        self.logo = Some(value.into());
        self
    }

    /// Short title for catalog display (sets org.opencontainers.image.title)
    #[must_use]
    pub fn with_title(mut self, value: impl Into<String>) -> Self {
        self.title = Some(value.into());
        self
    }

    /// One-line summary for catalog display (sets org.opencontainers.image.description)
    #[must_use]
    pub fn with_description(mut self, value: impl Into<String>) -> Self {
        self.description = Some(value.into());
        self
    }

    /// Comma-separated search keywords (sets sh.ocx.keywords)
    #[must_use]
    pub fn with_keywords(mut self, value: impl Into<String>) -> Self {
        self.keywords = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("from", &self.from, Presence::Optional, &[]);
        argv.flag("readme", &self.readme, Presence::Optional, &[]);
        argv.flag("logo", &self.logo, Presence::Optional, &[]);
        argv.flag("title", &self.title, Presence::Optional, &[]);
        argv.flag("description", &self.description, Presence::Optional, &[]);
        argv.flag("keywords", &self.keywords, Presence::Optional, &[]);
        argv.positional("identifier", [&self.identifier], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package deselect`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageDeselectArgs {
    /// Package identifiers to deselect
    packages: Vec<String>,
}

impl PackageDeselectArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package env`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageEnvArgs {
    /// Expose the package's full env, including private (self-only) entries. See `ocx exec --help`
    /// for full view semantics
    self_view: bool,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Resolve the content path via the installed candidate symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/candidates/<tag>`)
    candidate: bool,
    /// Resolve the content path via the current-selected symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/current`)
    current: bool,
    /// Resolve the content path via a link written by `ocx package install --link <PATH>`
    link: Option<PathBuf>,
    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    lazy_mode: Option<String>,
    /// Package identifiers to resolve the environment for
    packages: Vec<String>,
    /// Target shell for eval-safe export lines. A bare `--shell` autodetects it from `$SHELL` or
    /// the parent process and exits 64 when undetectable
    shell: Option<String>,
    /// Write the composed environment into a CI system's persistence channel. Bare `--ci`
    /// autodetects the provider and exits 64 when none is found
    ci: Option<String>,
    /// Write the `GitLab` export to this file instead of stdout
    export_file: Option<PathBuf>,
    /// Annotate each entry with its origin package or companion identifier
    show_patches: bool,
}

impl PackageEnvArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            self_view: false,
            env: Vec::new(),
            platform: None,
            candidate: false,
            current: false,
            link: None,
            lazy_mode: None,
            packages: packages.into_iter().map(Into::into).collect(),
            shell: None,
            ci: None,
            export_file: None,
            show_patches: false,
        }
    }

    /// Expose the package's full env, including private (self-only) entries. See `ocx exec --help`
    /// for full view semantics
    #[must_use]
    pub fn with_self_view(mut self, value: bool) -> Self {
        self.self_view = value;
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Resolve the content path via the installed candidate symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/candidates/<tag>`)
    #[must_use]
    pub fn with_candidate(mut self, value: bool) -> Self {
        self.candidate = value;
        self
    }

    /// Resolve the content path via the current-selected symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/current`)
    #[must_use]
    pub fn with_current(mut self, value: bool) -> Self {
        self.current = value;
        self
    }

    /// Resolve the content path via a link written by `ocx package install --link <PATH>`
    #[must_use]
    pub fn with_link(mut self, value: impl Into<PathBuf>) -> Self {
        self.link = Some(value.into());
        self
    }

    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    #[must_use]
    pub fn with_lazy_mode(mut self, value: impl Into<String>) -> Self {
        self.lazy_mode = Some(value.into());
        self
    }

    /// Target shell for eval-safe export lines. A bare `--shell` autodetects it from `$SHELL` or
    /// the parent process and exits 64 when undetectable
    #[must_use]
    pub fn with_shell(mut self, value: impl Into<String>) -> Self {
        self.shell = Some(value.into());
        self
    }

    /// Write the composed environment into a CI system's persistence channel. Bare `--ci`
    /// autodetects the provider and exits 64 when none is found
    #[must_use]
    pub fn with_ci(mut self, value: impl Into<String>) -> Self {
        self.ci = Some(value.into());
        self
    }

    /// Write the `GitLab` export to this file instead of stdout
    #[must_use]
    pub fn with_export_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.export_file = Some(value.into());
        self
    }

    /// Annotate each entry with its origin package or companion identifier
    #[must_use]
    pub fn with_show_patches(mut self, value: bool) -> Self {
        self.show_patches = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("self", self.self_view);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("candidate", self.candidate);
        argv.switch("current", self.current);
        argv.flag("link", &self.link, Presence::Optional, &[]);
        argv.flag("lazy-mode", &self.lazy_mode, Presence::Optional, &["never", "always"]);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
        argv.flag(
            "shell",
            &self.shell,
            Presence::Optional,
            &[
                "ash",
                "ksh",
                "dash",
                "bash",
                "elvish",
                "fish",
                "batch",
                "powershell",
                "zsh",
                "nushell",
            ],
        );
        argv.flag("ci", &self.ci, Presence::Optional, &["github", "gitlab"]);
        argv.flag("export-file", &self.export_file, Presence::Optional, &[]);
        argv.switch("show-patches", self.show_patches);
    }
}

/// The arguments of `ocx package exec`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageExecArgs {
    /// Remove every value OCX applied to the calling environment before composing
    isolate: bool,
    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    clean: bool,
    /// Expose the package's full env, including its private (self-only) entries. Off by default:
    /// only public + interface entries are loaded (the interface surface). Generated launchers use
    /// `ocx launcher exec` which enables self-view internally
    self_view: bool,
    /// Remove the packages from the store once the command finishes
    rm: bool,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Resolve the content path via the installed candidate symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/candidates/<tag>`)
    candidate: bool,
    /// Resolve the content path via the current-selected symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/current`)
    current: bool,
    /// Resolve the content path via a link written by `ocx package install --link <PATH>`
    link: Option<PathBuf>,
    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    lazy_mode: Option<String>,
    /// Directory to write this invocation's execution record into \[env: `OCX_RECORDS_DIR`\]
    /// \[config: records.dir\]
    dir: Option<PathBuf>,
    /// Filename template for the record, e.g. `{time}-{host}-{pid}.json` \[env:
    /// `OCX_RECORDS_NAME`\] \[config: records.name\]
    name: Option<String>,
    /// Package identifiers to layer environment from
    packages: Vec<String>,
    /// Command to execute, with arguments. The command will be executed with the environment with
    /// the packages
    command: Vec<String>,
}

impl PackageExecArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(
        packages: impl IntoIterator<Item = impl Into<String>>,
        command: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            isolate: false,
            clean: false,
            self_view: false,
            rm: false,
            env: Vec::new(),
            platform: None,
            candidate: false,
            current: false,
            link: None,
            lazy_mode: None,
            dir: None,
            name: None,
            packages: packages.into_iter().map(Into::into).collect(),
            command: command.into_iter().map(Into::into).collect(),
        }
    }

    /// Remove every value OCX applied to the calling environment before composing
    #[must_use]
    pub fn with_isolate(mut self, value: bool) -> Self {
        self.isolate = value;
        self
    }

    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    #[must_use]
    pub fn with_clean(mut self, value: bool) -> Self {
        self.clean = value;
        self
    }

    /// Expose the package's full env, including its private (self-only) entries. Off by default:
    /// only public + interface entries are loaded (the interface surface). Generated launchers use
    /// `ocx launcher exec` which enables self-view internally
    #[must_use]
    pub fn with_self_view(mut self, value: bool) -> Self {
        self.self_view = value;
        self
    }

    /// Remove the packages from the store once the command finishes
    #[must_use]
    pub fn with_rm(mut self, value: bool) -> Self {
        self.rm = value;
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Resolve the content path via the installed candidate symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/candidates/<tag>`)
    #[must_use]
    pub fn with_candidate(mut self, value: bool) -> Self {
        self.candidate = value;
        self
    }

    /// Resolve the content path via the current-selected symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/current`)
    #[must_use]
    pub fn with_current(mut self, value: bool) -> Self {
        self.current = value;
        self
    }

    /// Resolve the content path via a link written by `ocx package install --link <PATH>`
    #[must_use]
    pub fn with_link(mut self, value: impl Into<PathBuf>) -> Self {
        self.link = Some(value.into());
        self
    }

    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    #[must_use]
    pub fn with_lazy_mode(mut self, value: impl Into<String>) -> Self {
        self.lazy_mode = Some(value.into());
        self
    }

    /// Directory to write this invocation's execution record into \[env: `OCX_RECORDS_DIR`\]
    /// \[config: records.dir\]
    #[must_use]
    pub fn with_dir(mut self, value: impl Into<PathBuf>) -> Self {
        self.dir = Some(value.into());
        self
    }

    /// Filename template for the record, e.g. `{time}-{host}-{pid}.json` \[env:
    /// `OCX_RECORDS_NAME`\] \[config: records.name\]
    #[must_use]
    pub fn with_name(mut self, value: impl Into<String>) -> Self {
        self.name = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("isolate", self.isolate);
        argv.switch("clean", self.clean);
        argv.switch("self", self.self_view);
        argv.switch("rm", self.rm);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("candidate", self.candidate);
        argv.switch("current", self.current);
        argv.flag("link", &self.link, Presence::Optional, &[]);
        argv.flag("lazy-mode", &self.lazy_mode, Presence::Optional, &["never", "always"]);
        argv.flag("records-dir", &self.dir, Presence::Optional, &[]);
        argv.flag("records-name", &self.name, Presence::Optional, &[]);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
        argv.operand("command", &self.command, Presence::Required);
    }
}

/// The arguments of `ocx package export`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageExportArgs {
    /// Where to write the export: a directory, or the archive file with --archive; created when
    /// absent
    output: PathBuf,
    /// Write one archive file instead of a directory
    archive: bool,
    /// Export only this platform; repeat for several. Defaults to every platform the package
    /// publishes
    platforms: Vec<String>,
    /// Carry the signatures, `SBOMs` and attestations of each exported manifest (default)
    referrers: bool,
    /// Leave the signatures, `SBOMs` and attestations out; an offline import cannot verify them
    no_referrers: bool,
    /// Packages to export, as `registry/repository:tag` or `registry/repository@sha256:<hex>`
    packages: Vec<String>,
}

impl PackageExportArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(output: impl Into<PathBuf>, packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            output: output.into(),
            archive: false,
            platforms: Vec::new(),
            referrers: false,
            no_referrers: false,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Write one archive file instead of a directory
    #[must_use]
    pub fn with_archive(mut self, value: bool) -> Self {
        self.archive = value;
        self
    }

    /// Export only this platform; repeat for several. Defaults to every platform the package
    /// publishes
    #[must_use]
    pub fn with_platforms(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.platforms = value.into_iter().map(Into::into).collect();
        self
    }

    /// Carry the signatures, `SBOMs` and attestations of each exported manifest (default)
    #[must_use]
    pub fn with_referrers(mut self, value: bool) -> Self {
        self.referrers = value;
        self
    }

    /// Leave the signatures, `SBOMs` and attestations out; an offline import cannot verify them
    #[must_use]
    pub fn with_no_referrers(mut self, value: bool) -> Self {
        self.no_referrers = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("output", [&self.output], Presence::Required, &[]);
        argv.switch("archive", self.archive);
        argv.flag("platform", &self.platforms, Presence::Optional, &[]);
        argv.switch("referrers", self.referrers);
        argv.switch("no-referrers", self.no_referrers);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package import`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageImportArgs {
    /// The export directory (the one holding `ocx-export.json`, not its `index` or `blobs`
    /// subdirectory), or an archive file written with `--archive`
    input: PathBuf,
    /// Import only this platform; repeat for several. Defaults to the host platform
    platforms: Vec<String>,
    /// Packages to import; without any, every package the export lists. A named package may move a
    /// tag the local index pins differently
    packages: Vec<String>,
}

impl PackageImportArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(input: impl Into<PathBuf>) -> Self {
        Self {
            input: input.into(),
            platforms: Vec::new(),
            packages: Vec::new(),
        }
    }

    /// Import only this platform; repeat for several. Defaults to the host platform
    #[must_use]
    pub fn with_platforms(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.platforms = value.into_iter().map(Into::into).collect();
        self
    }

    /// Packages to import; without any, every package the export lists. A named package may move a
    /// tag the local index pins differently
    #[must_use]
    pub fn with_packages(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.packages = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("input", [&self.input], Presence::Required, Hyphen::Refuse);
        argv.flag("platform", &self.platforms, Presence::Optional, &[]);
        argv.positional("packages", &self.packages, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package inspect`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageInspectArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Platform-select through the index and emit the OCI resolution chain (pinned identifier and
    /// walk-order chain digests: index, manifest, config) alongside the metadata and layers.
    /// Without `--resolve` or `--closure`, an image index reference lists its platforms instead
    resolve: bool,
    /// Compute the metadata-only dependency closure without installing
    closure: bool,
    /// Package identifiers to inspect (each a tag or `@digest`)
    packages: Vec<String>,
}

impl PackageInspectArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            platform: None,
            env: Vec::new(),
            resolve: false,
            closure: false,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Platform-select through the index and emit the OCI resolution chain (pinned identifier and
    /// walk-order chain digests: index, manifest, config) alongside the metadata and layers.
    /// Without `--resolve` or `--closure`, an image index reference lists its platforms instead
    #[must_use]
    pub fn with_resolve(mut self, value: bool) -> Self {
        self.resolve = value;
        self
    }

    /// Compute the metadata-only dependency closure without installing
    #[must_use]
    pub fn with_closure(mut self, value: bool) -> Self {
        self.closure = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.switch("resolve", self.resolve);
        argv.switch("closure", self.closure);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package install`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageInstallArgs {
    /// Also set the installed version as current (creates the current symlink)
    select: bool,
    /// Also link the installed package at PATH, which keeps it from `ocx clean`. PATH must be
    /// absent or an earlier `--link`, else exit 65; takes one package
    link: Option<PathBuf>,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Verify the package's Sigstore signature before installing (default)
    verify: bool,
    /// Skip Sigstore signature verification \[env: `OCX_NO_VERIFY`\]
    no_verify: bool,
    /// Package identifiers to install
    packages: Vec<String>,
}

impl PackageInstallArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            select: false,
            link: None,
            platform: None,
            verify: false,
            no_verify: false,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Also set the installed version as current (creates the current symlink)
    #[must_use]
    pub fn with_select(mut self, value: bool) -> Self {
        self.select = value;
        self
    }

    /// Also link the installed package at PATH, which keeps it from `ocx clean`. PATH must be
    /// absent or an earlier `--link`, else exit 65; takes one package
    #[must_use]
    pub fn with_link(mut self, value: impl Into<PathBuf>) -> Self {
        self.link = Some(value.into());
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Verify the package's Sigstore signature before installing (default)
    #[must_use]
    pub fn with_verify(mut self, value: bool) -> Self {
        self.verify = value;
        self
    }

    /// Skip Sigstore signature verification \[env: `OCX_NO_VERIFY`\]
    #[must_use]
    pub fn with_no_verify(mut self, value: bool) -> Self {
        self.no_verify = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("select", self.select);
        argv.flag("link", &self.link, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("verify", self.verify);
        argv.switch("no-verify", self.no_verify);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package prune`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackagePruneArgs {
    /// Select every build of this pre-release and its rolling tag, e.g. `0.5.0-canary`
    prerelease: Option<String>,
    /// With `--prerelease`: keep the newest N builds and the rolling tag (N >= 1)
    keep_builds: Option<i64>,
    /// Delete tags the index does not mark ephemeral, or with no index to ask. A forced tag's index
    /// row stays until a reviewed announce removes it
    force: bool,
    /// Append each gone tag the index lists, one per line, for `ocx package announce --tags-file`.
    /// Creates the file if absent and keeps the tags already in it. Written on every run that gets
    /// past selection, empty included and even when the run then fails partway, never on a dry run.
    /// A forced delete of a tag the index does not list writes nothing
    tags_file: Option<PathBuf>,
    /// Delete through this forge's package API, for a registry that has no tag DELETE (`github`)
    forge: Option<String>,
    /// Run the safeguard and report; delete nothing, write nothing
    dry_run: bool,
    /// Package whose tags to delete, e.g. `ocx.acme.example/acme/tool`
    package: String,
    /// Delete exactly these tags
    tags: Vec<String>,
}

impl PackagePruneArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(package: impl Into<String>) -> Self {
        Self {
            prerelease: None,
            keep_builds: None,
            force: false,
            tags_file: None,
            forge: None,
            dry_run: false,
            package: package.into(),
            tags: Vec::new(),
        }
    }

    /// Select every build of this pre-release and its rolling tag, e.g. `0.5.0-canary`
    #[must_use]
    pub fn with_prerelease(mut self, value: impl Into<String>) -> Self {
        self.prerelease = Some(value.into());
        self
    }

    /// With `--prerelease`: keep the newest N builds and the rolling tag (N >= 1)
    #[must_use]
    pub fn with_keep_builds(mut self, value: i64) -> Self {
        self.keep_builds = Some(value);
        self
    }

    /// Delete tags the index does not mark ephemeral, or with no index to ask. A forced tag's index
    /// row stays until a reviewed announce removes it
    #[must_use]
    pub fn with_force(mut self, value: bool) -> Self {
        self.force = value;
        self
    }

    /// Append each gone tag the index lists, one per line, for `ocx package announce --tags-file`.
    /// Creates the file if absent and keeps the tags already in it. Written on every run that gets
    /// past selection, empty included and even when the run then fails partway, never on a dry run.
    /// A forced delete of a tag the index does not list writes nothing
    #[must_use]
    pub fn with_tags_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.tags_file = Some(value.into());
        self
    }

    /// Delete through this forge's package API, for a registry that has no tag DELETE (`github`)
    #[must_use]
    pub fn with_forge(mut self, value: impl Into<String>) -> Self {
        self.forge = Some(value.into());
        self
    }

    /// Run the safeguard and report; delete nothing, write nothing
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Delete exactly these tags
    #[must_use]
    pub fn with_tags(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tags = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("prerelease", &self.prerelease, Presence::Optional, &[]);
        argv.flag(
            "keep-builds",
            self.keep_builds.map(|number| number.to_string()),
            Presence::Optional,
            &[],
        );
        argv.switch("force", self.force);
        argv.flag("tags-file", &self.tags_file, Presence::Optional, &[]);
        argv.flag("forge", &self.forge, Presence::Optional, &["github", "gitlab"]);
        argv.switch("dry-run", self.dry_run);
        argv.positional("package", [&self.package], Presence::Required, Hyphen::Refuse);
        argv.positional("tags", &self.tags, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package pull`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackagePullArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Verify the package's Sigstore signature before installing (default)
    verify: bool,
    /// Skip Sigstore signature verification \[env: `OCX_NO_VERIFY`\]
    no_verify: bool,
    /// Package identifiers to pull
    packages: Vec<String>,
}

impl PackagePullArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            platform: None,
            verify: false,
            no_verify: false,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Verify the package's Sigstore signature before installing (default)
    #[must_use]
    pub fn with_verify(mut self, value: bool) -> Self {
        self.verify = value;
        self
    }

    /// Skip Sigstore signature verification \[env: `OCX_NO_VERIFY`\]
    #[must_use]
    pub fn with_no_verify(mut self, value: bool) -> Self {
        self.no_verify = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("verify", self.verify);
        argv.switch("no-verify", self.no_verify);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package push`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackagePushArgs {
    /// Will cascade rolling releases, ie. pushing 1.2.3 will also update 1.2, 1, etc
    cascade: bool,
    /// Let the pushed tag's variant also own the un-prefixed version track
    default: bool,
    /// Skip the keep tag
    no_keep_tag: bool,
    /// Append a UTC build-metadata segment to the published tag
    build_timestamp: Option<String>,
    /// Path to the package metadata JSON file. Defaults to a sibling of the first file layer (e.g.
    /// `pkg.tar.gz` -> `pkg-metadata.json`). Required when no file layers are provided
    metadata: Option<PathBuf>,
    /// Record an OCI annotation on the platform manifests and the published image index. Repeatable
    annotation: Vec<String>,
    /// Skip the annotations a push writes on the platform manifest by default
    no_default_annotations: bool,
    /// Stamp OCI annotations from the CI environment
    ci_annotations: Option<String>,
    /// After a successful push, append the pushed tag and any cascade tags to this file, one per
    /// line (creating it if absent), so `ocx package announce --tags-file` can pick them up
    tags_file: Option<PathBuf>,
    /// Attest this `CycloneDX` SBOM against the pushed manifest
    sbom: Option<PathBuf>,
    /// Sign each platform manifest this push writes, inline
    sign: bool,
    /// Fulcio CA endpoint (the keyless certificate issuer)
    fulcio_url: Option<String>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    signature_format: Option<String>,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    rekor_upload: bool,
    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    no_rekor_upload: bool,
    /// Target platform (e.g. `linux/amd64`, or `any` for platform-agnostic content)
    platform: Option<String>,
    /// Identifier under which the package is published (e.g. `repo:2.0.0`)
    identifier: Option<String>,
    /// Layers to push, in order (base layer first, top layer last)
    layers: Vec<String>,
    /// Read more layers from a file, or from stdin with `-`
    layers_from: Option<PathBuf>,
    /// Write a `__ocx.keep.sha256-<hex>` tag for each platform manifest published (default)
    keep_tag: bool,
}

impl PackagePushArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Will cascade rolling releases, ie. pushing 1.2.3 will also update 1.2, 1, etc
    #[must_use]
    pub fn with_cascade(mut self, value: bool) -> Self {
        self.cascade = value;
        self
    }

    /// Let the pushed tag's variant also own the un-prefixed version track
    #[must_use]
    pub fn with_default(mut self, value: bool) -> Self {
        self.default = value;
        self
    }

    /// Skip the keep tag
    #[must_use]
    pub fn with_no_keep_tag(mut self, value: bool) -> Self {
        self.no_keep_tag = value;
        self
    }

    /// Append a UTC build-metadata segment to the published tag
    #[must_use]
    pub fn with_build_timestamp(mut self, value: impl Into<String>) -> Self {
        self.build_timestamp = Some(value.into());
        self
    }

    /// Path to the package metadata JSON file. Defaults to a sibling of the first file layer (e.g.
    /// `pkg.tar.gz` -> `pkg-metadata.json`). Required when no file layers are provided
    #[must_use]
    pub fn with_metadata(mut self, value: impl Into<PathBuf>) -> Self {
        self.metadata = Some(value.into());
        self
    }

    /// Record an OCI annotation on the platform manifests and the published image index. Repeatable
    #[must_use]
    pub fn with_annotation(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.annotation = value.into_iter().map(Into::into).collect();
        self
    }

    /// Skip the annotations a push writes on the platform manifest by default
    #[must_use]
    pub fn with_no_default_annotations(mut self, value: bool) -> Self {
        self.no_default_annotations = value;
        self
    }

    /// Stamp OCI annotations from the CI environment
    #[must_use]
    pub fn with_ci_annotations(mut self, value: impl Into<String>) -> Self {
        self.ci_annotations = Some(value.into());
        self
    }

    /// After a successful push, append the pushed tag and any cascade tags to this file, one per
    /// line (creating it if absent), so `ocx package announce --tags-file` can pick them up
    #[must_use]
    pub fn with_tags_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.tags_file = Some(value.into());
        self
    }

    /// Attest this `CycloneDX` SBOM against the pushed manifest
    #[must_use]
    pub fn with_sbom(mut self, value: impl Into<PathBuf>) -> Self {
        self.sbom = Some(value.into());
        self
    }

    /// Sign each platform manifest this push writes, inline
    #[must_use]
    pub fn with_sign(mut self, value: bool) -> Self {
        self.sign = value;
        self
    }

    /// Fulcio CA endpoint (the keyless certificate issuer)
    #[must_use]
    pub fn with_fulcio_url(mut self, value: impl Into<String>) -> Self {
        self.fulcio_url = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    #[must_use]
    pub fn with_signature_format(mut self, value: impl Into<String>) -> Self {
        self.signature_format = Some(value.into());
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_rekor_upload(mut self, value: bool) -> Self {
        self.rekor_upload = value;
        self
    }

    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_no_rekor_upload(mut self, value: bool) -> Self {
        self.no_rekor_upload = value;
        self
    }

    /// Target platform (e.g. `linux/amd64`, or `any` for platform-agnostic content)
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Identifier under which the package is published (e.g. `repo:2.0.0`)
    #[must_use]
    pub fn with_identifier(mut self, value: impl Into<String>) -> Self {
        self.identifier = Some(value.into());
        self
    }

    /// Layers to push, in order (base layer first, top layer last)
    #[must_use]
    pub fn with_layers(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.layers = value.into_iter().map(Into::into).collect();
        self
    }

    /// Read more layers from a file, or from stdin with `-`
    #[must_use]
    pub fn with_layers_from(mut self, value: impl Into<PathBuf>) -> Self {
        self.layers_from = Some(value.into());
        self
    }

    /// Write a `__ocx.keep.sha256-<hex>` tag for each platform manifest published (default)
    #[must_use]
    pub fn with_keep_tag(mut self, value: bool) -> Self {
        self.keep_tag = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("cascade", self.cascade);
        argv.switch("default", self.default);
        argv.switch("no-keep-tag", self.no_keep_tag);
        argv.flag(
            "build-timestamp",
            &self.build_timestamp,
            Presence::Optional,
            &["datetime", "date", "none"],
        );
        argv.flag("metadata", &self.metadata, Presence::Optional, &[]);
        argv.flag("annotation", &self.annotation, Presence::Optional, &[]);
        argv.switch("no-default-annotations", self.no_default_annotations);
        argv.flag(
            "ci-annotations",
            &self.ci_annotations,
            Presence::Optional,
            &["github", "gitlab"],
        );
        argv.flag("tags-file", &self.tags_file, Presence::Optional, &[]);
        argv.flag("sbom", &self.sbom, Presence::Optional, &[]);
        argv.switch("sign", self.sign);
        argv.flag("fulcio-url", &self.fulcio_url, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.flag(
            "signature-format",
            &self.signature_format,
            Presence::Optional,
            &["bundle", "simplesigning", "both"],
        );
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.switch("rekor-upload", self.rekor_upload);
        argv.switch("no-rekor-upload", self.no_rekor_upload);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("identifier", &self.identifier, Presence::Optional, &[]);
        argv.positional("layers", &self.layers, Presence::Optional, Hyphen::Refuse);
        argv.flag("layers-from", &self.layers_from, Presence::Optional, &[]);
        argv.switch("keep-tag", self.keep_tag);
    }
}

/// The arguments of `ocx package receipt`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageReceiptArgs {
    /// Path to the bundle `ocx package create -o` wrote
    bundle: PathBuf,
}

impl PackageReceiptArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(bundle: impl Into<PathBuf>) -> Self {
        Self { bundle: bundle.into() }
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("bundle", [&self.bundle], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package sbom`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageSbomArgs {
    /// Platform of an image index to act on; defaults to the host platform
    platform: Option<String>,
    /// Write the SBOM document to PATH ("-" for stdout). Several candidates of one type resolve to
    /// the newest; otherwise exit 65 (`multiple_attestations`), a terminal exits 64; under
    /// `--no-verify` a stderr warning names the referrer digest
    output: Option<PathBuf>,
    /// Parse each SBOM and report component counts (`CycloneDX` 1.5-1.7 only)
    summary: bool,
    /// Restrict to one predicate type (for example cyclonedx or spdx)
    predicate_type: Option<String>,
    /// Expected certificate SAN (exact match)
    certificate_identity: Option<String>,
    /// Expected certificate OIDC issuer (exact match)
    certificate_oidc_issuer: Option<String>,
    /// Sigstore instance the signer used, named by the host of its Fulcio (`host\[:port\]`)
    sigstore: Option<String>,
    /// Cover the named package and every package in its dependency closure
    dependencies: bool,
    /// Cover the named package alone
    no_dependencies: bool,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Trust-root override: a Sigstore trusted-root JSON (or a directory holding
    /// `trusted_root.json`), named by a bare path or a file:// one. A file over 1 `MiB` or
    /// unreadable exits 74 \[env: `OCX_SIGSTORE_TRUSTED_ROOT`\] \[config:
    /// `sigstore.{name}.trusted_root`\]
    trusted_root: Option<PathBuf>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Bypass the referrers-capability cache for this invocation
    no_cache: bool,
    /// Require a verified signature; refuse unsigned attachments
    verify: bool,
    /// List documents without verifying anything; `--output` still writes the document, with one
    /// stderr warning naming the referrer digest \[env: `OCX_NO_VERIFY`\]
    no_verify: bool,
    /// Package identifier to read (`registry/repo:tag\[@digest\]`)
    identifier: String,
    /// Signature wire format to accept: bundle or simplesigning
    signature_format: Option<String>,
}

impl PackageSbomArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>) -> Self {
        Self {
            platform: None,
            output: None,
            summary: false,
            predicate_type: None,
            certificate_identity: None,
            certificate_oidc_issuer: None,
            sigstore: None,
            dependencies: false,
            no_dependencies: false,
            key: None,
            trusted_root: None,
            rekor_url: None,
            no_cache: false,
            verify: false,
            no_verify: false,
            identifier: identifier.into(),
            signature_format: None,
        }
    }

    /// Platform of an image index to act on; defaults to the host platform
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Write the SBOM document to PATH ("-" for stdout). Several candidates of one type resolve to
    /// the newest; otherwise exit 65 (`multiple_attestations`), a terminal exits 64; under
    /// `--no-verify` a stderr warning names the referrer digest
    #[must_use]
    pub fn with_output(mut self, value: impl Into<PathBuf>) -> Self {
        self.output = Some(value.into());
        self
    }

    /// Parse each SBOM and report component counts (`CycloneDX` 1.5-1.7 only)
    #[must_use]
    pub fn with_summary(mut self, value: bool) -> Self {
        self.summary = value;
        self
    }

    /// Restrict to one predicate type (for example cyclonedx or spdx)
    #[must_use]
    pub fn with_predicate_type(mut self, value: impl Into<String>) -> Self {
        self.predicate_type = Some(value.into());
        self
    }

    /// Expected certificate SAN (exact match)
    #[must_use]
    pub fn with_certificate_identity(mut self, value: impl Into<String>) -> Self {
        self.certificate_identity = Some(value.into());
        self
    }

    /// Expected certificate OIDC issuer (exact match)
    #[must_use]
    pub fn with_certificate_oidc_issuer(mut self, value: impl Into<String>) -> Self {
        self.certificate_oidc_issuer = Some(value.into());
        self
    }

    /// Sigstore instance the signer used, named by the host of its Fulcio (`host\[:port\]`)
    #[must_use]
    pub fn with_sigstore(mut self, value: impl Into<String>) -> Self {
        self.sigstore = Some(value.into());
        self
    }

    /// Cover the named package and every package in its dependency closure
    #[must_use]
    pub fn with_dependencies(mut self, value: bool) -> Self {
        self.dependencies = value;
        self
    }

    /// Cover the named package alone
    #[must_use]
    pub fn with_no_dependencies(mut self, value: bool) -> Self {
        self.no_dependencies = value;
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Trust-root override: a Sigstore trusted-root JSON (or a directory holding
    /// `trusted_root.json`), named by a bare path or a file:// one. A file over 1 `MiB` or
    /// unreadable exits 74 \[env: `OCX_SIGSTORE_TRUSTED_ROOT`\] \[config:
    /// `sigstore.{name}.trusted_root`\]
    #[must_use]
    pub fn with_trusted_root(mut self, value: impl Into<PathBuf>) -> Self {
        self.trusted_root = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Bypass the referrers-capability cache for this invocation
    #[must_use]
    pub fn with_no_cache(mut self, value: bool) -> Self {
        self.no_cache = value;
        self
    }

    /// Require a verified signature; refuse unsigned attachments
    #[must_use]
    pub fn with_verify(mut self, value: bool) -> Self {
        self.verify = value;
        self
    }

    /// List documents without verifying anything; `--output` still writes the document, with one
    /// stderr warning naming the referrer digest \[env: `OCX_NO_VERIFY`\]
    #[must_use]
    pub fn with_no_verify(mut self, value: bool) -> Self {
        self.no_verify = value;
        self
    }

    /// Signature wire format to accept: bundle or simplesigning
    #[must_use]
    pub fn with_signature_format(mut self, value: impl Into<String>) -> Self {
        self.signature_format = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("output", &self.output, Presence::Optional, &[]);
        argv.switch("summary", self.summary);
        argv.flag("type", &self.predicate_type, Presence::Optional, &[]);
        argv.flag(
            "certificate-identity",
            &self.certificate_identity,
            Presence::Optional,
            &[],
        );
        argv.flag(
            "certificate-oidc-issuer",
            &self.certificate_oidc_issuer,
            Presence::Optional,
            &[],
        );
        argv.flag("sigstore", &self.sigstore, Presence::Optional, &[]);
        argv.switch("dependencies", self.dependencies);
        argv.switch("no-dependencies", self.no_dependencies);
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.flag("sigstore-trusted-root", &self.trusted_root, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.switch("no-cache", self.no_cache);
        argv.switch("verify", self.verify);
        argv.switch("no-verify", self.no_verify);
        argv.positional("identifier", [&self.identifier], Presence::Required, Hyphen::Refuse);
        argv.flag(
            "signature-format",
            &self.signature_format,
            Presence::Optional,
            &["bundle", "simplesigning", "both"],
        );
    }
}

/// The arguments of `ocx package select`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageSelectArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Package identifiers to select
    packages: Vec<String>,
}

impl PackageSelectArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            platform: None,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package sign`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageSignArgs {
    /// Narrow into one platform of an image index
    platform: Option<String>,
    /// Fulcio CA endpoint (the keyless certificate issuer)
    fulcio_url: Option<String>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Read the OIDC identity token from this file (highest precedence)
    identity_token_file: Option<PathBuf>,
    /// Read the OIDC identity token from stdin (second precedence)
    identity_token_stdin: Option<Secret>,
    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    no_tty: bool,
    /// Bypass the referrers-capability cache for this invocation
    no_cache: bool,
    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    signature_format: Option<String>,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    rekor_upload: bool,
    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    no_rekor_upload: bool,
    /// Tags to sweep. Repeatable, and accepts a comma-separated list
    tags: Vec<String>,
    /// Read tags from a file, one per line or comma-separated
    tags_file: Option<PathBuf>,
    /// Package identifier to sign (`registry/repo:tag\[@digest\]`)
    identifier: String,
}

impl PackageSignArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>) -> Self {
        Self {
            platform: None,
            fulcio_url: None,
            rekor_url: None,
            identity_token_file: None,
            identity_token_stdin: None,
            no_tty: false,
            no_cache: false,
            signature_format: None,
            key: None,
            rekor_upload: false,
            no_rekor_upload: false,
            tags: Vec::new(),
            tags_file: None,
            identifier: identifier.into(),
        }
    }

    /// Narrow into one platform of an image index
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Fulcio CA endpoint (the keyless certificate issuer)
    #[must_use]
    pub fn with_fulcio_url(mut self, value: impl Into<String>) -> Self {
        self.fulcio_url = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Read the OIDC identity token from this file (highest precedence)
    #[must_use]
    pub fn with_identity_token_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.identity_token_file = Some(value.into());
        self
    }

    /// Read the OIDC identity token from stdin (second precedence)
    #[must_use]
    pub fn with_identity_token_stdin(mut self, value: Secret) -> Self {
        self.identity_token_stdin = Some(value);
        self
    }

    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    #[must_use]
    pub fn with_no_tty(mut self, value: bool) -> Self {
        self.no_tty = value;
        self
    }

    /// Bypass the referrers-capability cache for this invocation
    #[must_use]
    pub fn with_no_cache(mut self, value: bool) -> Self {
        self.no_cache = value;
        self
    }

    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    #[must_use]
    pub fn with_signature_format(mut self, value: impl Into<String>) -> Self {
        self.signature_format = Some(value.into());
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_rekor_upload(mut self, value: bool) -> Self {
        self.rekor_upload = value;
        self
    }

    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_no_rekor_upload(mut self, value: bool) -> Self {
        self.no_rekor_upload = value;
        self
    }

    /// Tags to sweep. Repeatable, and accepts a comma-separated list
    #[must_use]
    pub fn with_tags(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.tags = value.into_iter().map(Into::into).collect();
        self
    }

    /// Read tags from a file, one per line or comma-separated
    #[must_use]
    pub fn with_tags_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.tags_file = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("fulcio-url", &self.fulcio_url, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.flag(
            "identity-token-file",
            &self.identity_token_file,
            Presence::Optional,
            &[],
        );
        argv.secret("identity-token-stdin", self.identity_token_stdin.as_ref());
        argv.switch("no-tty", self.no_tty);
        argv.switch("no-cache", self.no_cache);
        argv.flag(
            "signature-format",
            &self.signature_format,
            Presence::Optional,
            &["bundle", "simplesigning", "both"],
        );
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.switch("rekor-upload", self.rekor_upload);
        argv.switch("no-rekor-upload", self.no_rekor_upload);
        argv.flag("tags", &self.tags, Presence::Optional, &[]);
        argv.flag("tags-file", &self.tags_file, Presence::Optional, &[]);
        argv.positional("identifier", [&self.identifier], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package test`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PackageTestArgs {
    /// Path to the package metadata JSON file. Defaults to a sibling of the first file layer (e.g.
    /// `pkg.tar.gz` -> `pkg-metadata.json`). Required when no file layers are provided
    metadata: Option<PathBuf>,
    /// Target platform (e.g. `linux/amd64`). An explicit value is used as given. Omit it to take
    /// the platform the build receipt beside the bundle recorded; a usage error (exit 64) when
    /// neither names one. Parity with `package push`
    platform: Option<String>,
    /// Materialize into DIR instead of an auto-managed temp dir. DIR must not exist (created by
    /// OCX) or be empty. Implies keep - the dir is never deleted by OCX. Must reside on the same
    /// filesystem as `$OCX_HOME/layers/` - hardlink assembly does not fall back to copy
    output: Option<PathBuf>,
    /// Preserve the temp build directory after the command exits. Path is printed to stderr.
    /// Default temp root is `$OCX_HOME/temp/test/`
    keep: bool,
    /// Compose the package's private env surface (default: interface surface). Same semantics as
    /// `ocx exec --self` / `ocx env --self`
    self_view: bool,
    /// Remove every value OCX applied to the calling environment before composing
    isolate: bool,
    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    clean: bool,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Identifier under which the package is materialized. Tag form (`repo:tag`) only; an explicit
    /// `@digest` is rejected (the digest is computed locally during this command and supplying one
    /// would conflict)
    identifier: String,
    /// Layers, in order (base first, top last). Same syntax as `package push`: either a path to a
    /// `.tar.gz`/`.tar.xz`/`.tar.zst` archive, or `sha256:<hex>.<ext>` referring to a layer already
    /// present in the target registry. Digest refs are auto-pulled from the registry on demand; in
    /// `--offline`, missing digest blobs error with `PolicyBlocked`
    layers: Vec<String>,
    /// Read more layers from a file, or from stdin with `-`
    layers_from: Option<PathBuf>,
    /// Path to a Starlark test script. Mutually exclusive with the trailing command. When given,
    /// the materialized package env is interpreted by the embedded engine instead of exec'ing a
    /// command
    script: Option<PathBuf>,
    /// Write a `JUnit` XML report for the scripted run to PATH, truncating an existing file, even
    /// on a red run; needs `--script`, and an unwritable path exits 74
    junit: Option<PathBuf>,
    /// Command to execute inside the composed env, with arguments. Required unless `--script` is
    /// given (exactly one of the two forms must be supplied)
    command: Vec<String>,
}

impl PackageTestArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>) -> Self {
        Self {
            metadata: None,
            platform: None,
            output: None,
            keep: false,
            self_view: false,
            isolate: false,
            clean: false,
            env: Vec::new(),
            identifier: identifier.into(),
            layers: Vec::new(),
            layers_from: None,
            script: None,
            junit: None,
            command: Vec::new(),
        }
    }

    /// Path to the package metadata JSON file. Defaults to a sibling of the first file layer (e.g.
    /// `pkg.tar.gz` -> `pkg-metadata.json`). Required when no file layers are provided
    #[must_use]
    pub fn with_metadata(mut self, value: impl Into<PathBuf>) -> Self {
        self.metadata = Some(value.into());
        self
    }

    /// Target platform (e.g. `linux/amd64`). An explicit value is used as given. Omit it to take
    /// the platform the build receipt beside the bundle recorded; a usage error (exit 64) when
    /// neither names one. Parity with `package push`
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Materialize into DIR instead of an auto-managed temp dir. DIR must not exist (created by
    /// OCX) or be empty. Implies keep - the dir is never deleted by OCX. Must reside on the same
    /// filesystem as `$OCX_HOME/layers/` - hardlink assembly does not fall back to copy
    #[must_use]
    pub fn with_output(mut self, value: impl Into<PathBuf>) -> Self {
        self.output = Some(value.into());
        self
    }

    /// Preserve the temp build directory after the command exits. Path is printed to stderr.
    /// Default temp root is `$OCX_HOME/temp/test/`
    #[must_use]
    pub fn with_keep(mut self, value: bool) -> Self {
        self.keep = value;
        self
    }

    /// Compose the package's private env surface (default: interface surface). Same semantics as
    /// `ocx exec --self` / `ocx env --self`
    #[must_use]
    pub fn with_self_view(mut self, value: bool) -> Self {
        self.self_view = value;
        self
    }

    /// Remove every value OCX applied to the calling environment before composing
    #[must_use]
    pub fn with_isolate(mut self, value: bool) -> Self {
        self.isolate = value;
        self
    }

    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    #[must_use]
    pub fn with_clean(mut self, value: bool) -> Self {
        self.clean = value;
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Layers, in order (base first, top last). Same syntax as `package push`: either a path to a
    /// `.tar.gz`/`.tar.xz`/`.tar.zst` archive, or `sha256:<hex>.<ext>` referring to a layer already
    /// present in the target registry. Digest refs are auto-pulled from the registry on demand; in
    /// `--offline`, missing digest blobs error with `PolicyBlocked`
    #[must_use]
    pub fn with_layers(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.layers = value.into_iter().map(Into::into).collect();
        self
    }

    /// Read more layers from a file, or from stdin with `-`
    #[must_use]
    pub fn with_layers_from(mut self, value: impl Into<PathBuf>) -> Self {
        self.layers_from = Some(value.into());
        self
    }

    /// Path to a Starlark test script. Mutually exclusive with the trailing command. When given,
    /// the materialized package env is interpreted by the embedded engine instead of exec'ing a
    /// command
    #[must_use]
    pub fn with_script(mut self, value: impl Into<PathBuf>) -> Self {
        self.script = Some(value.into());
        self
    }

    /// Write a `JUnit` XML report for the scripted run to PATH, truncating an existing file, even
    /// on a red run; needs `--script`, and an unwritable path exits 74
    #[must_use]
    pub fn with_junit(mut self, value: impl Into<PathBuf>) -> Self {
        self.junit = Some(value.into());
        self
    }

    /// Command to execute inside the composed env, with arguments. Required unless `--script` is
    /// given (exactly one of the two forms must be supplied)
    #[must_use]
    pub fn with_command(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.command = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("metadata", &self.metadata, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("output", &self.output, Presence::Optional, &[]);
        argv.switch("keep", self.keep);
        argv.switch("self", self.self_view);
        argv.switch("isolate", self.isolate);
        argv.switch("clean", self.clean);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.flag("identifier", [&self.identifier], Presence::Required, &[]);
        argv.positional("layers", &self.layers, Presence::Optional, Hyphen::Refuse);
        argv.flag("layers-from", &self.layers_from, Presence::Optional, &[]);
        argv.flag("script", &self.script, Presence::Optional, &[]);
        argv.flag("junit", &self.junit, Presence::Optional, &[]);
        argv.operand("command", &self.command, Presence::Optional);
    }
}

/// The arguments of `ocx package uninstall`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageUninstallArgs {
    /// Also remove the current symlink (equivalent to also running `ocx package deselect`)
    deselect: bool,
    /// Also delete each package this command unlinks, when nothing else references it
    purge: bool,
    /// Leave unlinked packages on disk for `ocx clean`. The default
    no_purge: bool,
    /// Package identifiers to uninstall
    packages: Vec<String>,
}

impl PackageUninstallArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            deselect: false,
            purge: false,
            no_purge: false,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Also remove the current symlink (equivalent to also running `ocx package deselect`)
    #[must_use]
    pub fn with_deselect(mut self, value: bool) -> Self {
        self.deselect = value;
        self
    }

    /// Also delete each package this command unlinks, when nothing else references it
    #[must_use]
    pub fn with_purge(mut self, value: bool) -> Self {
        self.purge = value;
        self
    }

    /// Leave unlinked packages on disk for `ocx clean`. The default
    #[must_use]
    pub fn with_no_purge(mut self, value: bool) -> Self {
        self.no_purge = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("deselect", self.deselect);
        argv.switch("purge", self.purge);
        argv.switch("no-purge", self.no_purge);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package vendor`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageVendorArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Directory to write; absent or empty
    output: PathBuf,
    /// Write `manifest.json` only: no package content and no launcher
    manifest_only: bool,
    /// How links are written: keep, copy or skip. Default: keep
    link_mode: Option<String>,
    /// Mode for symbolic links; overrides `--link-mode`
    symlink_mode: Option<String>,
    /// Mode for hard links; overrides `--link-mode`
    hardlink_mode: Option<String>,
    /// Apply site patches to the vendored packages \[env: `OCX_VENDOR_PATCHES`\]
    vendor_patches: bool,
    /// Write the packages as published, without site patches
    no_vendor_patches: bool,
    /// Packages to vendor, as `registry/repository:tag` or `registry/repository@sha256:<hex>`
    packages: Vec<String>,
}

impl PackageVendorArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(output: impl Into<PathBuf>, packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            platform: None,
            output: output.into(),
            manifest_only: false,
            link_mode: None,
            symlink_mode: None,
            hardlink_mode: None,
            vendor_patches: false,
            no_vendor_patches: false,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Write `manifest.json` only: no package content and no launcher
    #[must_use]
    pub fn with_manifest_only(mut self, value: bool) -> Self {
        self.manifest_only = value;
        self
    }

    /// How links are written: keep, copy or skip. Default: keep
    #[must_use]
    pub fn with_link_mode(mut self, value: impl Into<String>) -> Self {
        self.link_mode = Some(value.into());
        self
    }

    /// Mode for symbolic links; overrides `--link-mode`
    #[must_use]
    pub fn with_symlink_mode(mut self, value: impl Into<String>) -> Self {
        self.symlink_mode = Some(value.into());
        self
    }

    /// Mode for hard links; overrides `--link-mode`
    #[must_use]
    pub fn with_hardlink_mode(mut self, value: impl Into<String>) -> Self {
        self.hardlink_mode = Some(value.into());
        self
    }

    /// Apply site patches to the vendored packages \[env: `OCX_VENDOR_PATCHES`\]
    #[must_use]
    pub fn with_vendor_patches(mut self, value: bool) -> Self {
        self.vendor_patches = value;
        self
    }

    /// Write the packages as published, without site patches
    #[must_use]
    pub fn with_no_vendor_patches(mut self, value: bool) -> Self {
        self.no_vendor_patches = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("output", [&self.output], Presence::Required, &[]);
        argv.switch("manifest-only", self.manifest_only);
        argv.flag(
            "link-mode",
            &self.link_mode,
            Presence::Optional,
            &["keep", "copy", "skip"],
        );
        argv.flag(
            "symlink-mode",
            &self.symlink_mode,
            Presence::Optional,
            &["keep", "copy", "skip"],
        );
        argv.flag(
            "hardlink-mode",
            &self.hardlink_mode,
            Presence::Optional,
            &["keep", "copy", "skip"],
        );
        argv.switch("vendor-patches", self.vendor_patches);
        argv.switch("no-vendor-patches", self.no_vendor_patches);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx package verify`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageVerifyArgs {
    /// Platform of an image index to act on; defaults to the host platform
    platform: Option<String>,
    /// Expected certificate SAN (exact match)
    certificate_identity: Option<String>,
    /// Expected certificate OIDC issuer (exact match)
    certificate_oidc_issuer: Option<String>,
    /// Sigstore instance the signer used, named by the host of its Fulcio (`host\[:port\]`)
    sigstore: Option<String>,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Verify a signed in-toto attestation instead of an artifact signature
    attestation: bool,
    /// Restrict to one predicate type (for example cyclonedx or spdx); requires `--attestation`
    predicate_type: Option<String>,
    /// Accept a keyless cosign sidecar that carries no transparency-log entry
    allow_unlogged_signature: bool,
    /// Bypass the referrers-capability cache for this invocation
    no_cache: bool,
    /// Trust-root override: a Sigstore trusted-root JSON (or a directory holding
    /// `trusted_root.json`), named by a bare path or a file:// one. A file over 1 `MiB` or
    /// unreadable exits 74 \[env: `OCX_SIGSTORE_TRUSTED_ROOT`\] \[config:
    /// `sigstore.{name}.trusted_root`\]
    trusted_root: Option<PathBuf>,
    /// Package identifier to verify (`registry/repo:tag\[@digest\]`)
    identifier: String,
    /// Signature wire format to accept: bundle or simplesigning
    signature_format: Option<String>,
}

impl PackageVerifyArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>) -> Self {
        Self {
            platform: None,
            certificate_identity: None,
            certificate_oidc_issuer: None,
            sigstore: None,
            key: None,
            rekor_url: None,
            attestation: false,
            predicate_type: None,
            allow_unlogged_signature: false,
            no_cache: false,
            trusted_root: None,
            identifier: identifier.into(),
            signature_format: None,
        }
    }

    /// Platform of an image index to act on; defaults to the host platform
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Expected certificate SAN (exact match)
    #[must_use]
    pub fn with_certificate_identity(mut self, value: impl Into<String>) -> Self {
        self.certificate_identity = Some(value.into());
        self
    }

    /// Expected certificate OIDC issuer (exact match)
    #[must_use]
    pub fn with_certificate_oidc_issuer(mut self, value: impl Into<String>) -> Self {
        self.certificate_oidc_issuer = Some(value.into());
        self
    }

    /// Sigstore instance the signer used, named by the host of its Fulcio (`host\[:port\]`)
    #[must_use]
    pub fn with_sigstore(mut self, value: impl Into<String>) -> Self {
        self.sigstore = Some(value.into());
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Verify a signed in-toto attestation instead of an artifact signature
    #[must_use]
    pub fn with_attestation(mut self, value: bool) -> Self {
        self.attestation = value;
        self
    }

    /// Restrict to one predicate type (for example cyclonedx or spdx); requires `--attestation`
    #[must_use]
    pub fn with_predicate_type(mut self, value: impl Into<String>) -> Self {
        self.predicate_type = Some(value.into());
        self
    }

    /// Accept a keyless cosign sidecar that carries no transparency-log entry
    #[must_use]
    pub fn with_allow_unlogged_signature(mut self, value: bool) -> Self {
        self.allow_unlogged_signature = value;
        self
    }

    /// Bypass the referrers-capability cache for this invocation
    #[must_use]
    pub fn with_no_cache(mut self, value: bool) -> Self {
        self.no_cache = value;
        self
    }

    /// Trust-root override: a Sigstore trusted-root JSON (or a directory holding
    /// `trusted_root.json`), named by a bare path or a file:// one. A file over 1 `MiB` or
    /// unreadable exits 74 \[env: `OCX_SIGSTORE_TRUSTED_ROOT`\] \[config:
    /// `sigstore.{name}.trusted_root`\]
    #[must_use]
    pub fn with_trusted_root(mut self, value: impl Into<PathBuf>) -> Self {
        self.trusted_root = Some(value.into());
        self
    }

    /// Signature wire format to accept: bundle or simplesigning
    #[must_use]
    pub fn with_signature_format(mut self, value: impl Into<String>) -> Self {
        self.signature_format = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag(
            "certificate-identity",
            &self.certificate_identity,
            Presence::Optional,
            &[],
        );
        argv.flag(
            "certificate-oidc-issuer",
            &self.certificate_oidc_issuer,
            Presence::Optional,
            &[],
        );
        argv.flag("sigstore", &self.sigstore, Presence::Optional, &[]);
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.switch("attestation", self.attestation);
        argv.flag("type", &self.predicate_type, Presence::Optional, &[]);
        argv.switch("allow-unlogged-signature", self.allow_unlogged_signature);
        argv.switch("no-cache", self.no_cache);
        argv.flag("sigstore-trusted-root", &self.trusted_root, Presence::Optional, &[]);
        argv.positional("identifier", [&self.identifier], Presence::Required, Hyphen::Refuse);
        argv.flag(
            "signature-format",
            &self.signature_format,
            Presence::Optional,
            &["bundle", "simplesigning", "both"],
        );
    }
}

/// The arguments of `ocx package which`.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageWhichArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Resolve the content path via the installed candidate symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/candidates/<tag>`)
    candidate: bool,
    /// Resolve the content path via the current-selected symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/current`)
    current: bool,
    /// Resolve the content path via a link written by `ocx package install --link <PATH>`
    link: Option<PathBuf>,
    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    lazy_mode: Option<String>,
    /// Package identifiers to resolve
    packages: Vec<String>,
}

impl PackageWhichArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(packages: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            platform: None,
            candidate: false,
            current: false,
            link: None,
            lazy_mode: None,
            packages: packages.into_iter().map(Into::into).collect(),
        }
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Resolve the content path via the installed candidate symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/candidates/<tag>`)
    #[must_use]
    pub fn with_candidate(mut self, value: bool) -> Self {
        self.candidate = value;
        self
    }

    /// Resolve the content path via the current-selected symlink
    /// (`~/.ocx/symlinks/<registry>/<repo>/current`)
    #[must_use]
    pub fn with_current(mut self, value: bool) -> Self {
        self.current = value;
        self
    }

    /// Resolve the content path via a link written by `ocx package install --link <PATH>`
    #[must_use]
    pub fn with_link(mut self, value: impl Into<PathBuf>) -> Self {
        self.link = Some(value.into());
        self
    }

    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    #[must_use]
    pub fn with_lazy_mode(mut self, value: impl Into<String>) -> Self {
        self.lazy_mode = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("candidate", self.candidate);
        argv.switch("current", self.current);
        argv.flag("link", &self.link, Presence::Optional, &[]);
        argv.flag("lazy-mode", &self.lazy_mode, Presence::Optional, &["never", "always"]);
        argv.positional("packages", &self.packages, Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx patch publish`.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchPublishArgs {
    /// Path to the patch descriptor JSON file to publish
    descriptor: PathBuf,
    /// Publish the descriptor as the global descriptor so it applies to every base. Stored at the
    /// reserved `global` repository in the patch registry. Mutually exclusive with a base
    /// identifier
    global: bool,
    /// Base identifier whose package-specific patch path receives the descriptor. Omit with
    /// `--global` for the global descriptor
    base: Option<String>,
    /// Patch registry to publish to, as `HOST/PATH` (e.g. registry.corp.example/ocx-patches)
    /// \[config: patches.registry\]
    registry: Option<String>,
}

impl PatchPublishArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(descriptor: impl Into<PathBuf>) -> Self {
        Self {
            descriptor: descriptor.into(),
            global: false,
            base: None,
            registry: None,
        }
    }

    /// Publish the descriptor as the global descriptor so it applies to every base. Stored at the
    /// reserved `global` repository in the patch registry. Mutually exclusive with a base
    /// identifier
    #[must_use]
    pub fn with_global(mut self, value: bool) -> Self {
        self.global = value;
        self
    }

    /// Base identifier whose package-specific patch path receives the descriptor. Omit with
    /// `--global` for the global descriptor
    #[must_use]
    pub fn with_base(mut self, value: impl Into<String>) -> Self {
        self.base = Some(value.into());
        self
    }

    /// Patch registry to publish to, as `HOST/PATH` (e.g. registry.corp.example/ocx-patches)
    /// \[config: patches.registry\]
    #[must_use]
    pub fn with_registry(mut self, value: impl Into<String>) -> Self {
        self.registry = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("descriptor", [&self.descriptor], Presence::Required, &[]);
        argv.switch("global", self.global);
        argv.positional("base", &self.base, Presence::Optional, Hyphen::Refuse);
        argv.flag("registry", &self.registry, Presence::Optional, &[]);
    }
}

/// The arguments of `ocx patch push`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct PatchPushArgs {
    /// Identifier under which the rule document is published (e.g. `corp/patches/java:1.2.0`)
    identifier: String,
    /// Update rolling tags derived from the version tag
    cascade: bool,
    /// Sign the pushed document before any tag is written
    sign: bool,
    /// Fulcio CA endpoint (the keyless certificate issuer)
    fulcio_url: Option<String>,
    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    rekor_url: Option<String>,
    /// Read the OIDC identity token from this file (highest precedence)
    identity_token_file: Option<PathBuf>,
    /// Read the OIDC identity token from stdin (second precedence)
    identity_token_stdin: Option<Secret>,
    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    no_tty: bool,
    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    signature_format: Option<String>,
    /// Sign or verify with a key pair instead of keyless Sigstore
    key: Option<String>,
    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    rekor_upload: bool,
    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    no_rekor_upload: bool,
    /// The authored rule document to publish
    rules: PathBuf,
}

impl PatchPushArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifier: impl Into<String>, rules: impl Into<PathBuf>) -> Self {
        Self {
            identifier: identifier.into(),
            cascade: false,
            sign: false,
            fulcio_url: None,
            rekor_url: None,
            identity_token_file: None,
            identity_token_stdin: None,
            no_tty: false,
            signature_format: None,
            key: None,
            rekor_upload: false,
            no_rekor_upload: false,
            rules: rules.into(),
        }
    }

    /// Update rolling tags derived from the version tag
    #[must_use]
    pub fn with_cascade(mut self, value: bool) -> Self {
        self.cascade = value;
        self
    }

    /// Sign the pushed document before any tag is written
    #[must_use]
    pub fn with_sign(mut self, value: bool) -> Self {
        self.sign = value;
        self
    }

    /// Fulcio CA endpoint (the keyless certificate issuer)
    #[must_use]
    pub fn with_fulcio_url(mut self, value: impl Into<String>) -> Self {
        self.fulcio_url = Some(value.into());
        self
    }

    /// Rekor transparency-log endpoint \[config: `sigstore.{name}.rekor_url`\]
    #[must_use]
    pub fn with_rekor_url(mut self, value: impl Into<String>) -> Self {
        self.rekor_url = Some(value.into());
        self
    }

    /// Read the OIDC identity token from this file (highest precedence)
    #[must_use]
    pub fn with_identity_token_file(mut self, value: impl Into<PathBuf>) -> Self {
        self.identity_token_file = Some(value.into());
        self
    }

    /// Read the OIDC identity token from stdin (second precedence)
    #[must_use]
    pub fn with_identity_token_stdin(mut self, value: Secret) -> Self {
        self.identity_token_stdin = Some(value);
        self
    }

    /// Suppress the interactive browser `OAuth` fallback (CI / headless)
    #[must_use]
    pub fn with_no_tty(mut self, value: bool) -> Self {
        self.no_tty = value;
        self
    }

    /// Signature wire format: bundle (default), simplesigning, or both. A sidecar appends a layer,
    /// never replacing one; `attest` with no signing identity refuses it (exit 64)
    #[must_use]
    pub fn with_signature_format(mut self, value: impl Into<String>) -> Self {
        self.signature_format = Some(value.into());
        self
    }

    /// Sign or verify with a key pair instead of keyless Sigstore
    #[must_use]
    pub fn with_key(mut self, value: impl Into<String>) -> Self {
        self.key = Some(value.into());
        self
    }

    /// Record the signature in the Rekor transparency log \[config:
    /// `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_rekor_upload(mut self, value: bool) -> Self {
        self.rekor_upload = value;
        self
    }

    /// Skip the Rekor entry \[config: `sigstore.{name}.rekor_upload`\]
    #[must_use]
    pub fn with_no_rekor_upload(mut self, value: bool) -> Self {
        self.no_rekor_upload = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("identifier", [&self.identifier], Presence::Required, &[]);
        argv.switch("cascade", self.cascade);
        argv.switch("sign", self.sign);
        argv.flag("fulcio-url", &self.fulcio_url, Presence::Optional, &[]);
        argv.flag("rekor-url", &self.rekor_url, Presence::Optional, &[]);
        argv.flag(
            "identity-token-file",
            &self.identity_token_file,
            Presence::Optional,
            &[],
        );
        argv.secret("identity-token-stdin", self.identity_token_stdin.as_ref());
        argv.switch("no-tty", self.no_tty);
        argv.flag(
            "signature-format",
            &self.signature_format,
            Presence::Optional,
            &["bundle", "simplesigning", "both"],
        );
        argv.flag("key", &self.key, Presence::Optional, &[]);
        argv.switch("rekor-upload", self.rekor_upload);
        argv.switch("no-rekor-upload", self.no_rekor_upload);
        argv.positional("rules", [&self.rules], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx patch sync`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PatchSyncArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
}

impl PatchSyncArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
    }
}

/// The arguments of `ocx patch test`.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchTestArgs {
    /// Path to the version 1 patch descriptor JSON file to compose
    descriptor: Option<PathBuf>,
    /// Path to the authored rule document (version 2) to evaluate
    rules: Option<PathBuf>,
    /// Fact to evaluate the rules with, as `NAME=VALUE`. Repeatable
    facts: Vec<String>,
    /// Target platform for composing the environment. Defaults to the host platform
    platform: Option<String>,
    /// Use the base's own surface, the one its launchers see, instead of its consumers'
    self_view: bool,
    /// Path to a local archive for a companion package, read without a registry round-trip; needs a
    /// `<archive-stem>-metadata.json` sidecar whose identifier names a companion the descriptor
    /// lists. Repeatable
    companion_archives: Vec<PathBuf>,
    /// Base identifier to compose the descriptor onto
    base: String,
    /// Patch registry to compose against, as `HOST/PATH` (e.g. registry.corp.example/ocx-patches)
    /// \[config: patches.registry\]
    registry: Option<String>,
    /// Path to a Starlark test script to run in the composed environment. Mutually exclusive with a
    /// trailing command
    script: Option<PathBuf>,
    /// Remove every value OCX applied to the calling environment before composing
    isolate: bool,
    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    clean: bool,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Command to run in the composed environment, after `--`. Mutually exclusive with `--script`.
    /// When neither is given, the composed environment is printed
    command: Vec<String>,
}

impl PatchTestArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            descriptor: None,
            rules: None,
            facts: Vec::new(),
            platform: None,
            self_view: false,
            companion_archives: Vec::new(),
            base: base.into(),
            registry: None,
            script: None,
            isolate: false,
            clean: false,
            env: Vec::new(),
            command: Vec::new(),
        }
    }

    /// Path to the version 1 patch descriptor JSON file to compose
    #[must_use]
    pub fn with_descriptor(mut self, value: impl Into<PathBuf>) -> Self {
        self.descriptor = Some(value.into());
        self
    }

    /// Path to the authored rule document (version 2) to evaluate
    #[must_use]
    pub fn with_rules(mut self, value: impl Into<PathBuf>) -> Self {
        self.rules = Some(value.into());
        self
    }

    /// Fact to evaluate the rules with, as `NAME=VALUE`. Repeatable
    #[must_use]
    pub fn with_facts(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.facts = value.into_iter().map(Into::into).collect();
        self
    }

    /// Target platform for composing the environment. Defaults to the host platform
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Use the base's own surface, the one its launchers see, instead of its consumers'
    #[must_use]
    pub fn with_self_view(mut self, value: bool) -> Self {
        self.self_view = value;
        self
    }

    /// Path to a local archive for a companion package, read without a registry round-trip; needs a
    /// `<archive-stem>-metadata.json` sidecar whose identifier names a companion the descriptor
    /// lists. Repeatable
    #[must_use]
    pub fn with_companion_archives(mut self, value: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        self.companion_archives = value.into_iter().map(Into::into).collect();
        self
    }

    /// Patch registry to compose against, as `HOST/PATH` (e.g. registry.corp.example/ocx-patches)
    /// \[config: patches.registry\]
    #[must_use]
    pub fn with_registry(mut self, value: impl Into<String>) -> Self {
        self.registry = Some(value.into());
        self
    }

    /// Path to a Starlark test script to run in the composed environment. Mutually exclusive with a
    /// trailing command
    #[must_use]
    pub fn with_script(mut self, value: impl Into<PathBuf>) -> Self {
        self.script = Some(value.into());
        self
    }

    /// Remove every value OCX applied to the calling environment before composing
    #[must_use]
    pub fn with_isolate(mut self, value: bool) -> Self {
        self.isolate = value;
        self
    }

    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    #[must_use]
    pub fn with_clean(mut self, value: bool) -> Self {
        self.clean = value;
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Command to run in the composed environment, after `--`. Mutually exclusive with `--script`.
    /// When neither is given, the composed environment is printed
    #[must_use]
    pub fn with_command(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.command = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("descriptor", &self.descriptor, Presence::Optional, &[]);
        argv.flag("rules", &self.rules, Presence::Optional, &[]);
        argv.flag("fact", &self.facts, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("self", self.self_view);
        argv.flag("companion-archive", &self.companion_archives, Presence::Optional, &[]);
        argv.positional("base", [&self.base], Presence::Required, Hyphen::Refuse);
        argv.flag("registry", &self.registry, Presence::Optional, &[]);
        argv.flag("script", &self.script, Presence::Optional, &[]);
        argv.switch("isolate", self.isolate);
        argv.switch("clean", self.clean);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.operand("command", &self.command, Presence::Optional);
    }
}

/// The arguments of `ocx patch why`.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchWhyArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Use the base's own surface, the one its launchers see, instead of its consumers'
    self_view: bool,
    /// Base identifier to trace patch provenance for
    base: String,
}

impl PatchWhyArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            platform: None,
            self_view: false,
            base: base.into(),
        }
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Use the base's own surface, the one its launchers see, instead of its consumers'
    #[must_use]
    pub fn with_self_view(mut self, value: bool) -> Self {
        self.self_view = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.switch("self", self.self_view);
        argv.positional("base", [&self.base], Presence::Required, Hyphen::Refuse);
    }
}

/// The arguments of `ocx pull`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PullArgs {
    /// Preview which locked packages are unchanged vs. would be pulled
    dry_run: bool,
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    lazy_mode: Option<String>,
    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    consent: bool,
    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    no_consent: bool,
    /// Pull only these bindings, from within the selected groups
    names: Vec<String>,
}

impl PullArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Preview which locked packages are unchanged vs. would be pulled
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Control when a package's content downloads: now, or on first use \[env: `OCX_LAZY_MODE`\]
    #[must_use]
    pub fn with_lazy_mode(mut self, value: impl Into<String>) -> Self {
        self.lazy_mode = Some(value.into());
        self
    }

    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    #[must_use]
    pub fn with_consent(mut self, value: bool) -> Self {
        self.consent = value;
        self
    }

    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    #[must_use]
    pub fn with_no_consent(mut self, value: bool) -> Self {
        self.no_consent = value;
        self
    }

    /// Pull only these bindings, from within the selected groups
    #[must_use]
    pub fn with_names(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.names = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("dry-run", self.dry_run);
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("lazy-mode", &self.lazy_mode, Presence::Optional, &["never", "always"]);
        argv.switch("consent", self.consent);
        argv.switch("no-consent", self.no_consent);
        argv.positional("names", &self.names, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx remove`.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoveArgs {
    /// Bindings to remove (binding name or fully-qualified identifier, e.g. `node` or
    /// `ocx.sh/nodejs/node:24`)
    identifiers: Vec<String>,
    /// Target a specific group. Use `default` to target the implicit `\[tools\]` table, or a named
    /// group (e.g. `ci`) to target `\[group.ci\]`. Without this flag, all groups are searched; if
    /// the binding appears in more than one group an error is returned
    group: Option<String>,
    /// Also delete each package this command unlinks, when nothing else references it
    purge: bool,
    /// Leave unlinked packages on disk for `ocx clean`. The default
    no_purge: bool,
}

impl RemoveArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(identifiers: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            identifiers: identifiers.into_iter().map(Into::into).collect(),
            group: None,
            purge: false,
            no_purge: false,
        }
    }

    /// Target a specific group. Use `default` to target the implicit `\[tools\]` table, or a named
    /// group (e.g. `ci`) to target `\[group.ci\]`. Without this flag, all groups are searched; if
    /// the binding appears in more than one group an error is returned
    #[must_use]
    pub fn with_group(mut self, value: impl Into<String>) -> Self {
        self.group = Some(value.into());
        self
    }

    /// Also delete each package this command unlinks, when nothing else references it
    #[must_use]
    pub fn with_purge(mut self, value: bool) -> Self {
        self.purge = value;
        self
    }

    /// Leave unlinked packages on disk for `ocx clean`. The default
    #[must_use]
    pub fn with_no_purge(mut self, value: bool) -> Self {
        self.no_purge = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("identifiers", &self.identifiers, Presence::Required, Hyphen::Refuse);
        argv.flag("group", &self.group, Presence::Optional, &[]);
        argv.switch("purge", self.purge);
        argv.switch("no-purge", self.no_purge);
    }
}

/// The arguments of `ocx self activate`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct SelfActivateArgs {
    /// Target shell for activation output (`sh` is `dash`, `pwsh` is `powershell`, `nu` is
    /// `nushell`)
    shell: Option<String>,
    /// Force shell-completion injection on, regardless of session interactivity \[config:
    /// shell.completions\]
    completion: bool,
    /// Force shell-completion injection off \[env: `OCX_NO_COMPLETION`\] \[config:
    /// shell.completions\]
    no_completion: bool,
    /// Force the per-prompt hook on, regardless of session interactivity \[config: shell.hook\]
    hook: bool,
    /// Force the per-prompt hook off \[env: `OCX_NO_HOOK`\] \[config: shell.hook\]
    no_hook: bool,
}

impl SelfActivateArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Target shell for activation output (`sh` is `dash`, `pwsh` is `powershell`, `nu` is
    /// `nushell`)
    #[must_use]
    pub fn with_shell(mut self, value: impl Into<String>) -> Self {
        self.shell = Some(value.into());
        self
    }

    /// Force shell-completion injection on, regardless of session interactivity \[config:
    /// shell.completions\]
    #[must_use]
    pub fn with_completion(mut self, value: bool) -> Self {
        self.completion = value;
        self
    }

    /// Force shell-completion injection off \[env: `OCX_NO_COMPLETION`\] \[config:
    /// shell.completions\]
    #[must_use]
    pub fn with_no_completion(mut self, value: bool) -> Self {
        self.no_completion = value;
        self
    }

    /// Force the per-prompt hook on, regardless of session interactivity \[config: shell.hook\]
    #[must_use]
    pub fn with_hook(mut self, value: bool) -> Self {
        self.hook = value;
        self
    }

    /// Force the per-prompt hook off \[env: `OCX_NO_HOOK`\] \[config: shell.hook\]
    #[must_use]
    pub fn with_no_hook(mut self, value: bool) -> Self {
        self.no_hook = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag(
            "shell",
            &self.shell,
            Presence::Optional,
            &[
                "ash",
                "ksh",
                "dash",
                "bash",
                "elvish",
                "fish",
                "batch",
                "powershell",
                "zsh",
                "nushell",
            ],
        );
        argv.switch("completion", self.completion);
        argv.switch("no-completion", self.no_completion);
        argv.switch("hook", self.hook);
        argv.switch("no-hook", self.no_hook);
    }
}

/// The arguments of `ocx self setup`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct SelfSetupArgs {
    /// Turn the per-prompt shell hook on: writes `\[shell\] hook = true` \[config: shell.hook\]
    hook: bool,
    /// Turn the per-prompt shell hook off: writes `\[shell\] hook = false` \[env: `OCX_NO_HOOK`\]
    /// \[config: shell.hook\]
    no_hook: bool,
    /// Turn shell completions on: writes `\[shell\] completions = true` \[config:
    /// shell.completions\]
    completion: bool,
    /// Turn shell completions off: writes `\[shell\] completions = false` \[env:
    /// `OCX_NO_COMPLETION`\] \[config: shell.completions\]
    no_completion: bool,
    /// Record how a toolchain reaches PATH: writes `activate` to `$OCX_HOME/ocx.toml` \[env:
    /// `OCX_TOOLCHAIN_ACTIVATE`\]
    toolchain_activate: Option<String>,
    /// Version to install: tag, `sha256:<hex>`, or `tag@sha256:<hex>`
    version: Option<String>,
    /// Write the env files but touch neither a shell profile nor the session PATH \[env:
    /// `OCX_NO_MODIFY_PATH`\] \[config: `shell.modify_path`\]
    no_modify_path: bool,
    /// Target an explicit profile file. Repeatable \[config: shell.profiles\]
    profile: Vec<PathBuf>,
    /// Write no profile blocks at all \[config: shell.profiles\]
    no_profile: bool,
    /// Report the intended actions without writing anything
    dry_run: bool,
    /// Overwrite a managed block that carries user edits (the dirty state)
    force: bool,
    /// Adopt the corporate managed-config tier; an empty value (`--managed-config ""`) clears the
    /// seed and deletes the snapshot \[env: `OCX_MANAGED_CONFIG`\] \[config: managed.source\]
    managed_config: Option<String>,
}

impl SelfSetupArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Turn the per-prompt shell hook on: writes `\[shell\] hook = true` \[config: shell.hook\]
    #[must_use]
    pub fn with_hook(mut self, value: bool) -> Self {
        self.hook = value;
        self
    }

    /// Turn the per-prompt shell hook off: writes `\[shell\] hook = false` \[env: `OCX_NO_HOOK`\]
    /// \[config: shell.hook\]
    #[must_use]
    pub fn with_no_hook(mut self, value: bool) -> Self {
        self.no_hook = value;
        self
    }

    /// Turn shell completions on: writes `\[shell\] completions = true` \[config:
    /// shell.completions\]
    #[must_use]
    pub fn with_completion(mut self, value: bool) -> Self {
        self.completion = value;
        self
    }

    /// Turn shell completions off: writes `\[shell\] completions = false` \[env:
    /// `OCX_NO_COMPLETION`\] \[config: shell.completions\]
    #[must_use]
    pub fn with_no_completion(mut self, value: bool) -> Self {
        self.no_completion = value;
        self
    }

    /// Record how a toolchain reaches PATH: writes `activate` to `$OCX_HOME/ocx.toml` \[env:
    /// `OCX_TOOLCHAIN_ACTIVATE`\]
    #[must_use]
    pub fn with_toolchain_activate(mut self, value: impl Into<String>) -> Self {
        self.toolchain_activate = Some(value.into());
        self
    }

    /// Version to install: tag, `sha256:<hex>`, or `tag@sha256:<hex>`
    #[must_use]
    pub fn with_version(mut self, value: impl Into<String>) -> Self {
        self.version = Some(value.into());
        self
    }

    /// Write the env files but touch neither a shell profile nor the session PATH \[env:
    /// `OCX_NO_MODIFY_PATH`\] \[config: `shell.modify_path`\]
    #[must_use]
    pub fn with_no_modify_path(mut self, value: bool) -> Self {
        self.no_modify_path = value;
        self
    }

    /// Target an explicit profile file. Repeatable \[config: shell.profiles\]
    #[must_use]
    pub fn with_profile(mut self, value: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        self.profile = value.into_iter().map(Into::into).collect();
        self
    }

    /// Write no profile blocks at all \[config: shell.profiles\]
    #[must_use]
    pub fn with_no_profile(mut self, value: bool) -> Self {
        self.no_profile = value;
        self
    }

    /// Report the intended actions without writing anything
    #[must_use]
    pub fn with_dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }

    /// Overwrite a managed block that carries user edits (the dirty state)
    #[must_use]
    pub fn with_force(mut self, value: bool) -> Self {
        self.force = value;
        self
    }

    /// Adopt the corporate managed-config tier; an empty value (`--managed-config ""`) clears the
    /// seed and deletes the snapshot \[env: `OCX_MANAGED_CONFIG`\] \[config: managed.source\]
    #[must_use]
    pub fn with_managed_config(mut self, value: impl Into<String>) -> Self {
        self.managed_config = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("hook", self.hook);
        argv.switch("no-hook", self.no_hook);
        argv.switch("completion", self.completion);
        argv.switch("no-completion", self.no_completion);
        argv.flag(
            "toolchain-activate",
            &self.toolchain_activate,
            Presence::Optional,
            &["env", "bin", "none"],
        );
        argv.positional("version", &self.version, Presence::Optional, Hyphen::Refuse);
        argv.switch("no-modify-path", self.no_modify_path);
        argv.flag("profile", &self.profile, Presence::Optional, &[]);
        argv.switch("no-profile", self.no_profile);
        argv.switch("dry-run", self.dry_run);
        argv.switch("force", self.force);
        argv.flag("managed-config", &self.managed_config, Presence::Optional, &[]);
    }
}

/// The arguments of `ocx self update`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelfUpdateArgs {
    /// Check for a newer OCX version without installing it
    check: bool,
}

impl SelfUpdateArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Check for a newer OCX version without installing it
    #[must_use]
    pub fn with_check(mut self, value: bool) -> Self {
        self.check = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("check", self.check);
    }
}

/// The arguments of `ocx shell`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct ShellArgs {
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    env: Vec<String>,
    /// Compose digest paths instead of the toolchain links
    pinned: bool,
    /// Compose through the toolchain links instead of digest paths
    no_pinned: bool,
    /// Remove every value OCX applied to the calling environment before composing
    isolate: bool,
    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    clean: bool,
    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    consent: bool,
    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    no_consent: bool,
    /// Add a package that `ocx.toml` does not pin to the composed environment
    with: Vec<String>,
}

impl ShellArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Set an environment variable, or pass one by name. An unset NAME adds nothing; a TYPE without
    /// a value exits 64
    #[must_use]
    pub fn with_env(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.env = value.into_iter().map(Into::into).collect();
        self
    }

    /// Compose digest paths instead of the toolchain links
    #[must_use]
    pub fn with_pinned(mut self, value: bool) -> Self {
        self.pinned = value;
        self
    }

    /// Compose through the toolchain links instead of digest paths
    #[must_use]
    pub fn with_no_pinned(mut self, value: bool) -> Self {
        self.no_pinned = value;
        self
    }

    /// Remove every value OCX applied to the calling environment before composing
    #[must_use]
    pub fn with_isolate(mut self, value: bool) -> Self {
        self.isolate = value;
        self
    }

    /// Start the child from an empty environment holding only the composed variables (plus
    /// `SystemRoot` on Windows)
    #[must_use]
    pub fn with_clean(mut self, value: bool) -> Self {
        self.clean = value;
        self
    }

    /// Record a consent stamp (the default unless `OCX_NO_CONSENT` is set)
    #[must_use]
    pub fn with_consent(mut self, value: bool) -> Self {
        self.consent = value;
        self
    }

    /// Run without consenting to this project's shell activation \[env: `OCX_NO_CONSENT`\]
    #[must_use]
    pub fn with_no_consent(mut self, value: bool) -> Self {
        self.no_consent = value;
        self
    }

    /// Add a package that `ocx.toml` does not pin to the composed environment
    #[must_use]
    pub fn with_with(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.with = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("env", &self.env, Presence::Optional, &[]);
        argv.switch("pinned", self.pinned);
        argv.switch("no-pinned", self.no_pinned);
        argv.switch("isolate", self.isolate);
        argv.switch("clean", self.clean);
        argv.switch("consent", self.consent);
        argv.switch("no-consent", self.no_consent);
        argv.flag("with", &self.with, Presence::Optional, &[]);
    }
}

/// The arguments of `ocx shell allow`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellAllowArgs {
    /// The directory whose project to consent to (default: the current one)
    path: Option<PathBuf>,
}

impl ShellAllowArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The directory whose project to consent to (default: the current one)
    #[must_use]
    pub fn with_path(mut self, value: impl Into<PathBuf>) -> Self {
        self.path = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("path", &self.path, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx shell completion`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellCompletionArgs {
    /// Print nothing when completions are switched off for this session
    if_enabled: bool,
    /// The shell to generate the completions for: bash, elvish, fish, powershell or zsh. Omitted,
    /// it is detected from the parent shell
    shell: Option<String>,
}

impl ShellCompletionArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Print nothing when completions are switched off for this session
    #[must_use]
    pub fn with_if_enabled(mut self, value: bool) -> Self {
        self.if_enabled = value;
        self
    }

    /// The shell to generate the completions for: bash, elvish, fish, powershell or zsh. Omitted,
    /// it is detected from the parent shell
    #[must_use]
    pub fn with_shell(mut self, value: impl Into<String>) -> Self {
        self.shell = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("if-enabled", self.if_enabled);
        argv.flag(
            "shell",
            &self.shell,
            Presence::Optional,
            &[
                "ash",
                "ksh",
                "dash",
                "bash",
                "elvish",
                "fish",
                "batch",
                "powershell",
                "zsh",
                "nushell",
            ],
        );
    }
}

/// The arguments of `ocx shell revoke`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellRevokeArgs {
    /// The directory whose project to revoke (default: the current one)
    path: Option<PathBuf>,
}

impl ShellRevokeArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The directory whose project to revoke (default: the current one)
    #[must_use]
    pub fn with_path(mut self, value: impl Into<PathBuf>) -> Self {
        self.path = Some(value.into());
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.positional("path", &self.path, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx shell state`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShellStateArgs {
    /// Add the diagnostics behind the answer - the decoded state, the fingerprint watch set and the
    /// hook ladder
    verbose: bool,
}

impl ShellStateArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add the diagnostics behind the answer - the decoded state, the fingerprint watch set and the
    /// hook ladder
    #[must_use]
    pub fn with_verbose(mut self, value: bool) -> Self {
        self.verbose = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("verbose", self.verbose);
    }
}

/// The arguments of `ocx status`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatusArgs {
    /// Show each binding's host digest and locked platform count
    verbose: bool,
}

impl StatusArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Show each binding's host digest and locked platform count
    #[must_use]
    pub fn with_verbose(mut self, value: bool) -> Self {
        self.verbose = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("verbose", self.verbose);
    }
}

/// The arguments of `ocx update`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct UpdateArgs {
    /// Verify the candidate lock would match the predecessor and exit; exits 88 when a pin would
    /// change
    check: bool,
    /// List the bindings that did not move as well as the ones that did
    verbose: bool,
    /// Materialize resolved packages into the object store, installing on a local miss
    pull: bool,
    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    no_pull: bool,
    /// Also delete each package this command unlinks, when nothing else references it
    purge: bool,
    /// Leave unlinked packages on disk for `ocx clean`. The default
    no_purge: bool,
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Advance every binding in the named group(s); freeze the rest
    groups: Vec<String>,
    /// Binding names to advance; freeze every other pin
    names: Vec<String>,
}

impl UpdateArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Verify the candidate lock would match the predecessor and exit; exits 88 when a pin would
    /// change
    #[must_use]
    pub fn with_check(mut self, value: bool) -> Self {
        self.check = value;
        self
    }

    /// List the bindings that did not move as well as the ones that did
    #[must_use]
    pub fn with_verbose(mut self, value: bool) -> Self {
        self.verbose = value;
        self
    }

    /// Materialize resolved packages into the object store, installing on a local miss
    #[must_use]
    pub fn with_pull(mut self, value: bool) -> Self {
        self.pull = value;
        self
    }

    /// Skip materialization; resolve against local state only. Materialization is deferred to `ocx
    /// pull` or the first `ocx exec` / direnv hit
    #[must_use]
    pub fn with_no_pull(mut self, value: bool) -> Self {
        self.no_pull = value;
        self
    }

    /// Also delete each package this command unlinks, when nothing else references it
    #[must_use]
    pub fn with_purge(mut self, value: bool) -> Self {
        self.purge = value;
        self
    }

    /// Leave unlinked packages on disk for `ocx clean`. The default
    #[must_use]
    pub fn with_no_purge(mut self, value: bool) -> Self {
        self.no_purge = value;
        self
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Advance every binding in the named group(s); freeze the rest
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Binding names to advance; freeze every other pin
    #[must_use]
    pub fn with_names(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.names = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("check", self.check);
        argv.switch("verbose", self.verbose);
        argv.switch("pull", self.pull);
        argv.switch("no-pull", self.no_pull);
        argv.switch("purge", self.purge);
        argv.switch("no-purge", self.no_purge);
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.positional("names", &self.names, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx upgrade`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "one field per command-line switch")]
pub struct UpgradeArgs {
    /// Report the tags that would move and exit without writing
    check: bool,
    /// Allow a tag to move to a newer major version
    major: bool,
    /// List the bindings that were left alone as well as the ones that moved
    verbose: bool,
    /// Upgrade every binding in the named group(s); leave the rest
    groups: Vec<String>,
    /// Binding names to upgrade; leave every other binding as declared
    names: Vec<String>,
    /// Also delete each package this command unlinks, when nothing else references it
    purge: bool,
    /// Leave unlinked packages on disk for `ocx clean`. The default
    no_purge: bool,
}

impl UpgradeArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Report the tags that would move and exit without writing
    #[must_use]
    pub fn with_check(mut self, value: bool) -> Self {
        self.check = value;
        self
    }

    /// Allow a tag to move to a newer major version
    #[must_use]
    pub fn with_major(mut self, value: bool) -> Self {
        self.major = value;
        self
    }

    /// List the bindings that were left alone as well as the ones that moved
    #[must_use]
    pub fn with_verbose(mut self, value: bool) -> Self {
        self.verbose = value;
        self
    }

    /// Upgrade every binding in the named group(s); leave the rest
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Binding names to upgrade; leave every other binding as declared
    #[must_use]
    pub fn with_names(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.names = value.into_iter().map(Into::into).collect();
        self
    }

    /// Also delete each package this command unlinks, when nothing else references it
    #[must_use]
    pub fn with_purge(mut self, value: bool) -> Self {
        self.purge = value;
        self
    }

    /// Leave unlinked packages on disk for `ocx clean`. The default
    #[must_use]
    pub fn with_no_purge(mut self, value: bool) -> Self {
        self.no_purge = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("check", self.check);
        argv.switch("major", self.major);
        argv.switch("verbose", self.verbose);
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.positional("names", &self.names, Presence::Optional, Hyphen::Refuse);
        argv.switch("purge", self.purge);
        argv.switch("no-purge", self.no_purge);
    }
}

/// The arguments of `ocx vendor`.
#[derive(Clone, Debug, PartialEq)]
pub struct VendorArgs {
    /// Target platform to resolve packages against
    platform: Option<String>,
    /// Restrict to the named group(s)
    groups: Vec<String>,
    /// Directory to write; absent or empty
    output: PathBuf,
    /// Write `manifest.json` only: no package content and no launcher
    manifest_only: bool,
    /// How links are written: keep, copy or skip. Default: keep
    link_mode: Option<String>,
    /// Mode for symbolic links; overrides `--link-mode`
    symlink_mode: Option<String>,
    /// Mode for hard links; overrides `--link-mode`
    hardlink_mode: Option<String>,
    /// Apply site patches to the vendored packages \[env: `OCX_VENDOR_PATCHES`\]
    vendor_patches: bool,
    /// Write the packages as published, without site patches
    no_vendor_patches: bool,
    /// Tool names to vendor; every tool of the selected groups when omitted
    names: Vec<String>,
}

impl VendorArgs {
    /// The required arguments, every other one unset.
    #[must_use]
    pub fn new(output: impl Into<PathBuf>) -> Self {
        Self {
            platform: None,
            groups: Vec::new(),
            output: output.into(),
            manifest_only: false,
            link_mode: None,
            symlink_mode: None,
            hardlink_mode: None,
            vendor_patches: false,
            no_vendor_patches: false,
            names: Vec::new(),
        }
    }

    /// Target platform to resolve packages against
    #[must_use]
    pub fn with_platform(mut self, value: impl Into<String>) -> Self {
        self.platform = Some(value.into());
        self
    }

    /// Restrict to the named group(s)
    #[must_use]
    pub fn with_groups(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.groups = value.into_iter().map(Into::into).collect();
        self
    }

    /// Write `manifest.json` only: no package content and no launcher
    #[must_use]
    pub fn with_manifest_only(mut self, value: bool) -> Self {
        self.manifest_only = value;
        self
    }

    /// How links are written: keep, copy or skip. Default: keep
    #[must_use]
    pub fn with_link_mode(mut self, value: impl Into<String>) -> Self {
        self.link_mode = Some(value.into());
        self
    }

    /// Mode for symbolic links; overrides `--link-mode`
    #[must_use]
    pub fn with_symlink_mode(mut self, value: impl Into<String>) -> Self {
        self.symlink_mode = Some(value.into());
        self
    }

    /// Mode for hard links; overrides `--link-mode`
    #[must_use]
    pub fn with_hardlink_mode(mut self, value: impl Into<String>) -> Self {
        self.hardlink_mode = Some(value.into());
        self
    }

    /// Apply site patches to the vendored packages \[env: `OCX_VENDOR_PATCHES`\]
    #[must_use]
    pub fn with_vendor_patches(mut self, value: bool) -> Self {
        self.vendor_patches = value;
        self
    }

    /// Write the packages as published, without site patches
    #[must_use]
    pub fn with_no_vendor_patches(mut self, value: bool) -> Self {
        self.no_vendor_patches = value;
        self
    }

    /// Tool names to vendor; every tool of the selected groups when omitted
    #[must_use]
    pub fn with_names(mut self, value: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.names = value.into_iter().map(Into::into).collect();
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.flag("platform", &self.platform, Presence::Optional, &[]);
        argv.flag("group", &self.groups, Presence::Optional, &[]);
        argv.flag("output", [&self.output], Presence::Required, &[]);
        argv.switch("manifest-only", self.manifest_only);
        argv.flag(
            "link-mode",
            &self.link_mode,
            Presence::Optional,
            &["keep", "copy", "skip"],
        );
        argv.flag(
            "symlink-mode",
            &self.symlink_mode,
            Presence::Optional,
            &["keep", "copy", "skip"],
        );
        argv.flag(
            "hardlink-mode",
            &self.hardlink_mode,
            Presence::Optional,
            &["keep", "copy", "skip"],
        );
        argv.switch("vendor-patches", self.vendor_patches);
        argv.switch("no-vendor-patches", self.no_vendor_patches);
        argv.positional("names", &self.names, Presence::Optional, Hyphen::Refuse);
    }
}

/// The arguments of `ocx version`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VersionArgs {
    /// Emit enriched build provenance - commit, dirty flag, build time, target, rustc, CI run URL.
    /// JSON output always includes the populated subset; this flag only affects plain text
    verbose: bool,
}

impl VersionArgs {
    /// Every argument unset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Emit enriched build provenance - commit, dirty flag, build time, target, rustc, CI run URL.
    /// JSON output always includes the populated subset; this flag only affects plain text
    #[must_use]
    pub fn with_verbose(mut self, value: bool) -> Self {
        self.verbose = value;
        self
    }

    /// Appends the arguments to `argv`.
    pub(crate) fn push(&self, argv: &mut Argv) {
        argv.switch("verbose", self.verbose);
    }
}

impl Ocx {
    /// Print OCX version, registry, platform, shell, and home directory
    ///
    /// Runs `ocx about`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn about(&self) -> Result<About, Error> {
        let argv = self.argv(&["about"]);
        self.call("about", "About", argv)
    }

    /// Add one or more package bindings to ocx.toml
    ///
    /// Runs `ocx add`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn add(&self, arguments: &AddArgs) -> Result<LockReport, Error> {
        let mut argv = self.argv(&["add"]);
        arguments.push(&mut argv);
        self.call("add", "LockReport", argv)
    }

    /// Remove unreferenced objects, stale temp directories and the entry-point directories of other
    /// OCX builds
    ///
    /// Runs `ocx clean`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn clean(&self, arguments: &CleanArgs) -> Result<Clean, Error> {
        let mut argv = self.argv(&["clean"]);
        arguments.push(&mut argv);
        self.call("clean", "Clean", argv)
    }

    /// Push a config file as a `config.v2` document
    ///
    /// Runs `ocx config push`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn config_push(&self, arguments: &ConfigPushArgs) -> Result<PushReport, Error> {
        let mut argv = self.argv(&["config", "push"]);
        arguments.push(&mut argv);
        self.call("config push", "PushReport", argv)
    }

    /// Adopt (or clear) the corporate managed-config tier
    ///
    /// Runs `ocx config setup`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn config_setup(&self, arguments: &ConfigSetupArgs) -> Result<ConfigSetupData, Error> {
        let mut argv = self.argv(&["config", "setup"]);
        arguments.push(&mut argv);
        self.call("config setup", "ConfigSetupData", argv)
    }

    /// Test a config file and preview the configuration it would produce
    ///
    /// Runs `ocx config test`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn config_test(&self, arguments: &ConfigTestArgs) -> Result<ConfigTestData, Error> {
        let mut argv = self.argv(&["config", "test"]);
        arguments.push(&mut argv);
        self.call("config test", "ConfigTestData", argv)
    }

    /// Refresh the managed-config snapshot from the registry
    ///
    /// Runs `ocx config update`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn config_update(&self, arguments: &ConfigUpdateArgs) -> Result<Outcome<ConfigUpdateData>, Error> {
        let mut argv = self.argv(&["config", "update"]);
        arguments.push(&mut argv);
        self.call_outcome("config update", "ConfigUpdateData", argv)
    }

    /// Move this host to the successor its configuration names
    ///
    /// Runs `ocx config upgrade`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn config_upgrade(&self, arguments: &ConfigUpgradeArgs) -> Result<Outcome<ConfigUpgradeReport>, Error> {
        let mut argv = self.argv(&["config", "upgrade"]);
        arguments.push(&mut argv);
        self.call_outcome("config upgrade", "ConfigUpgradeReport", argv)
    }

    /// Explain where the configuration comes from and which layer decided each key
    ///
    /// Runs `ocx config why`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn config_why(&self, arguments: &ConfigWhyArgs) -> Result<ConfigWhyReport, Error> {
        let mut argv = self.argv(&["config", "why"]);
        arguments.push(&mut argv);
        self.call("config why", "ConfigWhyReport", argv)
    }

    /// Export the project toolchain as stateless shell exports (direnv entry point)
    ///
    /// Runs `ocx direnv export`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn direnv_export(&self, arguments: &DirenvExportArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["direnv", "export"]);
        arguments.push(&mut argv);
        self.call_raw("direnv export", &[], argv)
    }

    /// Create a `.envrc` wiring `ocx direnv export` into direnv
    ///
    /// Runs `ocx direnv init`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn direnv_init(&self, arguments: &DirenvInitArgs) -> Result<(), Error> {
        let mut argv = self.argv(&["direnv", "init"]);
        arguments.push(&mut argv);
        self.call_empty("direnv init", argv)
    }

    /// Compose and print the toolchain environment
    ///
    /// Runs `ocx env`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn env(&self, arguments: &EnvArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["env"]);
        arguments.push(&mut argv);
        self.call_raw("env", &["EnvVars"], argv)
    }

    /// Run a command with the composed environment from the project toolchain
    ///
    /// Runs `ocx exec`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn exec(&self, arguments: &ExecArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["exec"]);
        arguments.push(&mut argv);
        self.call_passthrough("exec", &[], argv)
    }

    /// (experimental) Write every package the project lock pins to a directory or archive file
    ///
    /// Runs `ocx export`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn export(&self, arguments: &ExportArgs) -> Result<ExportReport, Error> {
        let mut argv = self.argv(&["export"]);
        arguments.push(&mut argv);
        self.call("export", "ExportReport", argv)
    }

    /// (experimental) Assemble the project lock's packages from an export directory or archive,
    /// offline
    ///
    /// Runs `ocx import`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn import(&self, arguments: &ImportArgs) -> Result<ImportReport, Error> {
        let mut argv = self.argv(&["import"]);
        arguments.push(&mut argv);
        self.call("import", "ImportReport", argv)
    }

    /// List available repositories in the registry
    ///
    /// Runs `ocx index catalog`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn index_catalog(&self, arguments: &IndexCatalogArgs) -> Result<Catalog, Error> {
        let mut argv = self.argv(&["index", "catalog"]);
        arguments.push(&mut argv);
        self.call("index catalog", "Catalog", argv)
    }

    /// List available versions of a package
    ///
    /// Runs `ocx index list`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn index_list(&self, arguments: &IndexListArgs) -> Result<Tags, Error> {
        let mut argv = self.argv(&["index", "list"]);
        arguments.push(&mut argv);
        self.call("index list", "Tags", argv)
    }

    /// Rebuild a local index source's catalog from the root documents on disk
    ///
    /// Runs `ocx index regenerate`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn index_regenerate(&self, arguments: &IndexRegenerateArgs) -> Result<RegenerateReport, Error> {
        let mut argv = self.argv(&["index", "regenerate"]);
        arguments.push(&mut argv);
        self.call("index regenerate", "RegenerateReport", argv)
    }

    /// Sign a local index catalog
    ///
    /// Runs `ocx index sign`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn index_sign(&self, arguments: &IndexSignArgs) -> Result<IndexSignReport, Error> {
        let mut argv = self.argv(&["index", "sign"]);
        arguments.push(&mut argv);
        self.call("index sign", "IndexSignReport", argv)
    }

    /// Refresh every package one or more registries' catalogs list
    ///
    /// Runs `ocx index sync`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn index_sync(&self, arguments: &IndexSyncArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["index", "sync"]);
        arguments.push(&mut argv);
        self.call_raw("index sync", &["CatalogPreview"], argv)
    }

    /// Refresh the local index for one or more packages
    ///
    /// Runs `ocx index update`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn index_update(&self, arguments: &IndexUpdateArgs) -> Result<(), Error> {
        let mut argv = self.argv(&["index", "update"]);
        arguments.push(&mut argv);
        self.call_empty("index update", argv)
    }

    /// Create a minimal ocx.toml in the current directory
    ///
    /// Runs `ocx init`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn init(&self, arguments: &InitArgs) -> Result<(), Error> {
        let mut argv = self.argv(&["init"]);
        arguments.push(&mut argv);
        self.call_empty("init", argv)
    }

    /// Inspect what the project toolchain resolves to, without installing
    ///
    /// Runs `ocx inspect`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn inspect(&self, arguments: &InspectArgs) -> Result<Outcome<InspectReport>, Error> {
        let mut argv = self.argv(&["inspect"]);
        arguments.push(&mut argv);
        self.call_outcome("inspect", "InspectReport", argv)
    }

    /// Execute an installed package entry point from a generated launcher
    ///
    /// Runs `ocx launcher exec`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn launcher_exec(&self, arguments: &LauncherExecArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["launcher", "exec"]);
        arguments.push(&mut argv);
        self.call_passthrough("launcher exec", &[], argv)
    }

    /// Materialize a deferred package and run one of its declared names
    ///
    /// Runs `ocx launcher shim`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn launcher_shim(&self, arguments: &LauncherShimArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["launcher", "shim"]);
        arguments.push(&mut argv);
        self.call_passthrough("launcher shim", &[], argv)
    }

    /// Resolve package tags to digests and write ocx.lock
    ///
    /// Runs `ocx lock`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn lock(&self, arguments: &LockArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["lock"]);
        arguments.push(&mut argv);
        self.call_raw("lock", &["LockReport"], argv)
    }

    /// Authenticate to a registry and persist credentials
    ///
    /// Runs `ocx login`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn login(&self, arguments: &LoginArgs) -> Result<LoginResult, Error> {
        let mut argv = self.argv(&["login"]);
        arguments.push(&mut argv);
        self.call("login", "LoginResult", argv)
    }

    /// Remove credentials for a registry
    ///
    /// Runs `ocx logout`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn logout(&self, arguments: &LogoutArgs) -> Result<LogoutResult, Error> {
        let mut argv = self.argv(&["logout"]);
        arguments.push(&mut argv);
        self.call("logout", "LogoutResult", argv)
    }

    /// Observe an owner-curated set of registry tags and publish the rebuilt entry into the index
    ///
    /// Runs `ocx package announce`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_announce(&self, arguments: &PackageAnnounceArgs) -> Result<AnnounceReport, Error> {
        let mut argv = self.argv(&["package", "announce"]);
        arguments.push(&mut argv);
        self.call("package announce", "AnnounceReport", argv)
    }

    /// Attach an in-toto attestation to a published package manifest
    ///
    /// Runs `ocx package attest`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_attest(&self, arguments: &PackageAttestArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["package", "attest"]);
        arguments.push(&mut argv);
        self.call_raw(
            "package attest",
            &["AttestationReport", "SweepReport<AttestationReport>"],
            argv,
        )
    }

    /// Check where a package's rolling tags disagree with its versions
    ///
    /// Runs `ocx package cascade check`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_cascade_check(
        &self,
        arguments: &PackageCascadeCheckArgs,
    ) -> Result<Outcome<PackageCascadeCheck>, Error> {
        let mut argv = self.argv(&["package", "cascade", "check"]);
        arguments.push(&mut argv);
        self.call_outcome("package cascade check", "PackageCascadeCheck", argv)
    }

    /// Re-point a package's rolling tags at the content its versions imply
    ///
    /// Runs `ocx package cascade repair`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_cascade_repair(
        &self,
        arguments: &PackageCascadeRepairArgs,
    ) -> Result<Outcome<PackageCascadeRepair>, Error> {
        let mut argv = self.argv(&["package", "cascade", "repair"]);
        arguments.push(&mut argv);
        self.call_outcome("package cascade repair", "PackageCascadeRepair", argv)
    }

    /// Claim a package in the index so its tags can be announced
    ///
    /// Runs `ocx package claim`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_claim(&self, arguments: &PackageClaimArgs) -> Result<ClaimReport, Error> {
        let mut argv = self.argv(&["package", "claim"]);
        arguments.push(&mut argv);
        self.call("package claim", "ClaimReport", argv)
    }

    /// Promote an already-published package to another registry or repository
    ///
    /// Runs `ocx package copy`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_copy(&self, arguments: &PackageCopyArgs) -> Result<Outcome<CopyReport>, Error> {
        let mut argv = self.argv(&["package", "copy"]);
        arguments.push(&mut argv);
        self.call_outcome("package copy", "CopyReport", argv)
    }

    /// Creates an archive from a local package directory
    ///
    /// Runs `ocx package create`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_create(&self, arguments: &PackageCreateArgs) -> Result<(), Error> {
        let mut argv = self.argv(&["package", "create"]);
        arguments.push(&mut argv);
        self.call_empty("package create", argv)
    }

    /// Show the dependency tree for one or more installed packages
    ///
    /// Runs `ocx package deps`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_deps(&self, arguments: &PackageDepsArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["package", "deps"]);
        arguments.push(&mut argv);
        self.call_raw(
            "package deps",
            &["Dependencies", "DependenciesTrace", "FlatDependencies"],
            argv,
        )
    }

    /// Fetch description metadata (title, description, keywords) for one or more packages
    ///
    /// Runs `ocx package description pull`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_description_pull(
        &self,
        arguments: &PackageDescriptionPullArgs,
    ) -> Result<PackageDescriptions, Error> {
        let mut argv = self.argv(&["package", "description", "pull"]);
        arguments.push(&mut argv);
        self.call("package description pull", "PackageDescriptions", argv)
    }

    /// Push or update description metadata for a package repository
    ///
    /// Runs `ocx package description push`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_description_push(&self, arguments: &PackageDescriptionPushArgs) -> Result<(), Error> {
        let mut argv = self.argv(&["package", "description", "push"]);
        arguments.push(&mut argv);
        self.call_empty("package description push", argv)
    }

    /// Unmark the current version of one or more packages
    ///
    /// Runs `ocx package deselect`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_deselect(&self, arguments: &PackageDeselectArgs) -> Result<Removed, Error> {
        let mut argv = self.argv(&["package", "deselect"]);
        arguments.push(&mut argv);
        self.call("package deselect", "Removed", argv)
    }

    /// Print the resolved environment variables for one or more installed packages
    ///
    /// Runs `ocx package env`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_env(&self, arguments: &PackageEnvArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["package", "env"]);
        arguments.push(&mut argv);
        self.call_raw("package env", &["EnvVars"], argv)
    }

    /// Runs installed packages
    ///
    /// Runs `ocx package exec`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_exec(&self, arguments: &PackageExecArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["package", "exec"]);
        arguments.push(&mut argv);
        self.call_passthrough("package exec", &[], argv)
    }

    /// (experimental) Write packages and their blobs to a directory or archive file for offline
    /// transfer
    ///
    /// Runs `ocx package export`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_export(&self, arguments: &PackageExportArgs) -> Result<ExportReport, Error> {
        let mut argv = self.argv(&["package", "export"]);
        arguments.push(&mut argv);
        self.call("package export", "ExportReport", argv)
    }

    /// (experimental) Import packages from an export directory or archive without network access
    ///
    /// Runs `ocx package import`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_import(&self, arguments: &PackageImportArgs) -> Result<ImportReport, Error> {
        let mut argv = self.argv(&["package", "import"]);
        arguments.push(&mut argv);
        self.call("package import", "ImportReport", argv)
    }

    /// Inspect one or more package references (platforms, metadata, or resolution chain)
    ///
    /// Runs `ocx package inspect`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_inspect(&self, arguments: &PackageInspectArgs) -> Result<Outcome<InspectReport>, Error> {
        let mut argv = self.argv(&["package", "inspect"]);
        arguments.push(&mut argv);
        self.call_outcome("package inspect", "InspectReport", argv)
    }

    /// Install packages from a local or remote index (no `ocx.toml` touched)
    ///
    /// Runs `ocx package install`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_install(&self, arguments: &PackageInstallArgs) -> Result<Installs, Error> {
        let mut argv = self.argv(&["package", "install"]);
        arguments.push(&mut argv);
        self.call("package install", "Installs", argv)
    }

    /// Delete tags from a package's registry repository, guarded by the index
    ///
    /// Runs `ocx package prune`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_prune(&self, arguments: &PackagePruneArgs) -> Result<Outcome<PruneOutcome>, Error> {
        let mut argv = self.argv(&["package", "prune"]);
        arguments.push(&mut argv);
        self.call_outcome("package prune", "PackagePrune", argv)
    }

    /// Downloads packages into the local object store without creating install symlinks
    ///
    /// Runs `ocx package pull`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_pull(&self, arguments: &PackagePullArgs) -> Result<Paths, Error> {
        let mut argv = self.argv(&["package", "pull"]);
        arguments.push(&mut argv);
        self.call("package pull", "Paths", argv)
    }

    /// Push a package's layers and metadata to a registry
    ///
    /// Runs `ocx package push`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_push(&self, arguments: &PackagePushArgs) -> Result<Outcome<PushReport>, Error> {
        let mut argv = self.argv(&["package", "push"]);
        arguments.push(&mut argv);
        self.call_outcome("package push", "PushReport", argv)
    }

    /// Print the build receipt `ocx package create` wrote beside a bundle
    ///
    /// Runs `ocx package receipt`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_receipt(&self, arguments: &PackageReceiptArgs) -> Result<PackageReceipt, Error> {
        let mut argv = self.argv(&["package", "receipt"]);
        arguments.push(&mut argv);
        self.call("package receipt", "PackageReceipt", argv)
    }

    /// List or extract the SBOM attestations a published package carries
    ///
    /// Runs `ocx package sbom`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_sbom(&self, arguments: &PackageSbomArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["package", "sbom"]);
        arguments.push(&mut argv);
        self.call_raw("package sbom", &["SbomListingReport"], argv)
    }

    /// Mark the current version of one or more packages
    ///
    /// Runs `ocx package select`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_select(&self, arguments: &PackageSelectArgs) -> Result<Installs, Error> {
        let mut argv = self.argv(&["package", "select"]);
        arguments.push(&mut argv);
        self.call("package select", "Installs", argv)
    }

    /// Sign a published package's manifest (keyless Sigstore, via OCI Referrers)
    ///
    /// Runs `ocx package sign`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_sign(&self, arguments: &PackageSignArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["package", "sign"]);
        arguments.push(&mut argv);
        self.call_raw(
            "package sign",
            &["SignatureReport", "SweepReport<SignatureReport>"],
            argv,
        )
    }

    /// Test a package locally (no registry round-trip) by running a command in its env
    ///
    /// Runs `ocx package test`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_test(&self, arguments: &PackageTestArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["package", "test"]);
        arguments.push(&mut argv);
        self.call_passthrough("package test", &["ScriptRunReport"], argv)
    }

    /// Remove an installed candidate for one or more packages
    ///
    /// Runs `ocx package uninstall`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_uninstall(&self, arguments: &PackageUninstallArgs) -> Result<Removed, Error> {
        let mut argv = self.argv(&["package", "uninstall"]);
        arguments.push(&mut argv);
        self.call("package uninstall", "Removed", argv)
    }

    /// (experimental) Write packages, launchers and a manifest to a relocatable directory
    ///
    /// Runs `ocx package vendor`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_vendor(&self, arguments: &PackageVendorArgs) -> Result<VendorReport, Error> {
        let mut argv = self.argv(&["package", "vendor"]);
        arguments.push(&mut argv);
        self.call("package vendor", "VendorReport", argv)
    }

    /// Verify a published package's Sigstore signature (keyless, via OCI Referrers)
    ///
    /// Runs `ocx package verify`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_verify(&self, arguments: &PackageVerifyArgs) -> Result<VerificationReport, Error> {
        let mut argv = self.argv(&["package", "verify"]);
        arguments.push(&mut argv);
        self.call("package verify", "VerificationReport", argv)
    }

    /// Resolve installed packages and print their package-root (or, with `--candidate`/`--current`,
    /// install-symlink) paths
    ///
    /// Runs `ocx package which`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn package_which(&self, arguments: &PackageWhichArgs) -> Result<LocatedPaths, Error> {
        let mut argv = self.argv(&["package", "which"]);
        arguments.push(&mut argv);
        self.call("package which", "LocatedPaths", argv)
    }

    /// Freeze companion package digests to a snapshot for reproducible builds
    ///
    /// Runs `ocx patch freeze`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn patch_freeze(&self) -> Result<PatchFreezeReport, Error> {
        let argv = self.argv(&["patch", "freeze"]);
        self.call("patch freeze", "PatchFreezeReport", argv)
    }

    /// Publish a patch descriptor to the patch registry
    ///
    /// Runs `ocx patch publish`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn patch_publish(&self, arguments: &PatchPublishArgs) -> Result<PatchPublishReport, Error> {
        let mut argv = self.argv(&["patch", "publish"]);
        arguments.push(&mut argv);
        self.call("patch publish", "PatchPublishReport", argv)
    }

    /// Push a patch rule document to the patch registry
    ///
    /// Runs `ocx patch push`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn patch_push(&self, arguments: &PatchPushArgs) -> Result<PushReport, Error> {
        let mut argv = self.argv(&["patch", "push"]);
        arguments.push(&mut argv);
        self.call("patch push", "PushReport", argv)
    }

    /// Sync patch rule sets from the registry; refresh older descriptors
    ///
    /// Runs `ocx patch sync`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn patch_sync(&self, arguments: &PatchSyncArgs) -> Result<Outcome<PatchSyncReport>, Error> {
        let mut argv = self.argv(&["patch", "sync"]);
        arguments.push(&mut argv);
        self.call_outcome("patch sync", "PatchSyncReport", argv)
    }

    /// Compose a patch rule document onto a base locally, without publishing
    ///
    /// Runs `ocx patch test`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn patch_test(&self, arguments: &PatchTestArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["patch", "test"]);
        arguments.push(&mut argv);
        self.call_passthrough("patch test", &["PatchTestReport", "ScriptRunReport"], argv)
    }

    /// Show which companion contributes each patched env var to a base, and by which rule
    ///
    /// Runs `ocx patch why`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn patch_why(&self, arguments: &PatchWhyArgs) -> Result<PatchWhyReport, Error> {
        let mut argv = self.argv(&["patch", "why"]);
        arguments.push(&mut argv);
        self.call("patch why", "PatchWhyReport", argv)
    }

    /// Pre-warm the object store, then render the project toolchain
    ///
    /// Runs `ocx pull`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn pull(&self, arguments: &PullArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["pull"]);
        arguments.push(&mut argv);
        self.call_raw("pull", &["PullDryRun", "WarmedPaths"], argv)
    }

    /// Remove one or more package bindings from ocx.toml
    ///
    /// Runs `ocx remove`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn remove(&self, arguments: &RemoveArgs) -> Result<LockReport, Error> {
        let mut argv = self.argv(&["remove"]);
        arguments.push(&mut argv);
        self.call("remove", "LockReport", argv)
    }

    /// Sourced from `$OCX_HOME/env.sh` at shell startup to activate OCX in the current shell.
    /// Prepends `$OCX_HOME/symlinks/.../bin` to `PATH`, injects completions (unless
    /// `OCX_NO_COMPLETION=1`) and evaluates the global toolchain env, idempotently, so a re-source
    /// never duplicates an entry
    ///
    /// Runs `ocx self activate`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn self_activate(&self, arguments: &SelfActivateArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["self", "activate"]);
        arguments.push(&mut argv);
        self.call_raw("self activate", &[], argv)
    }

    /// Set up OCX shell integration (create or refresh it)
    ///
    /// Runs `ocx self setup`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn self_setup(&self, arguments: &SelfSetupArgs) -> Result<SelfSetupData, Error> {
        let mut argv = self.argv(&["self", "setup"]);
        arguments.push(&mut argv);
        self.call("self setup", "SelfSetupData", argv)
    }

    /// Update OCX itself to the latest released version. Without `--check`, downloads the newest
    /// release and activates it; with `--check`, reports the result without installing
    ///
    /// Runs `ocx self update`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn self_update(&self, arguments: &SelfUpdateArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["self", "update"]);
        arguments.push(&mut argv);
        self.call_raw("self update", &["SelfUpdateData", "UpdateCheckData"], argv)
    }

    /// Open your shell inside the project environment
    ///
    /// Runs `ocx shell`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn shell(&self, arguments: &ShellArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["shell"]);
        arguments.push(&mut argv);
        self.call_passthrough("shell", &[], argv)
    }

    /// Consent to a project's shell activation
    ///
    /// Runs `ocx shell allow`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn shell_allow(&self, arguments: &ShellAllowArgs) -> Result<(), Error> {
        let mut argv = self.argv(&["shell", "allow"]);
        arguments.push(&mut argv);
        self.call_empty("shell allow", argv)
    }

    /// Generate shell completion scripts
    ///
    /// Runs `ocx shell completion`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn shell_completion(&self, arguments: &ShellCompletionArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["shell", "completion"]);
        arguments.push(&mut argv);
        self.call_raw("shell completion", &[], argv)
    }

    /// Withdraw a project's consent stamp
    ///
    /// Runs `ocx shell revoke`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn shell_revoke(&self, arguments: &ShellRevokeArgs) -> Result<(), Error> {
        let mut argv = self.argv(&["shell", "revoke"]);
        arguments.push(&mut argv);
        self.call_empty("shell revoke", argv)
    }

    /// Report the shell integration's state, and why it is inert when it is
    ///
    /// Runs `ocx shell state`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn shell_state(&self, arguments: &ShellStateArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["shell", "state"]);
        arguments.push(&mut argv);
        self.call_raw("shell state", &["ShellStateReport", "VerboseShellState"], argv)
    }

    /// Show what ocx.toml and ocx.lock declare, without resolving anything
    ///
    /// Runs `ocx status`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn status(&self, arguments: &StatusArgs) -> Result<StatusReport, Error> {
        let mut argv = self.argv(&["status"]);
        arguments.push(&mut argv);
        self.call("status", "StatusReport", argv)
    }

    /// Re-resolve declared tags against the registry; the default group or a subset
    ///
    /// Runs `ocx update`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn update(&self, arguments: &UpdateArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["update"]);
        arguments.push(&mut argv);
        self.call_raw("update", &["UpdateReport", "VerboseUpdateReport"], argv)
    }

    /// Move declared tags in ocx.toml to the newest published release
    ///
    /// Runs `ocx upgrade`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn upgrade(&self, arguments: &UpgradeArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["upgrade"]);
        arguments.push(&mut argv);
        self.call_raw("upgrade", &["UpgradeReport", "VerboseUpgradeReport"], argv)
    }

    /// (experimental) Write the project's tools, entry points and a manifest to a relocatable
    /// directory
    ///
    /// Runs `ocx vendor`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn vendor(&self, arguments: &VendorArgs) -> Result<VendorReport, Error> {
        let mut argv = self.argv(&["vendor"]);
        arguments.push(&mut argv);
        self.call("vendor", "VendorReport", argv)
    }

    /// Print the version of OCX
    ///
    /// Runs `ocx version`.
    ///
    /// # Errors
    ///
    /// [`Error::Ocx`] when `ocx` fails with an error document, [`Error::Exited`] when it fails without one, and the
    /// errors of running it and decoding what it printed.
    pub fn version(&self, arguments: &VersionArgs) -> Result<Raw, Error> {
        let mut argv = self.argv(&["version"]);
        arguments.push(&mut argv);
        self.call_raw("version", &["VerboseVersionData", "VersionData"], argv)
    }
}
