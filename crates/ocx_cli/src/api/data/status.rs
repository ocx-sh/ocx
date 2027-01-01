// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Wire shape for `ocx status` — what `ocx.toml` and `ocx.lock` say, verbatim.
//!
//! Nothing here resolves (platform, metadata, path anchoring): that is `ocx inspect`'s job.

use std::collections::BTreeMap;

use ocx_console::{Annotation, DataInterface, Theme, TreeItem};
use ocx_oci::{Platform, Selection};
use ocx_package::metadata::env::modifier::ModifierKind;
use ocx_project::{PackageSettings, ProjectConfig, ProjectEnv, ProjectLock};
use ocx_util::time::Timestamp;
use serde::Serialize;

use crate::api::Printable;

// Not `ProjectEnv`'s own `Serialize`: its TOML grammar mixes strings and tables per key.
/// One declared environment value, normalized: `kind` and `value` are always emitted.
#[derive(Serialize, schemars::JsonSchema)]
pub struct EnvValueOut {
    /// How the value combines with the variable's existing value.
    kind: ModifierKind,
    /// The declared separator for a `list`-typed value. `None` for every
    /// other kind, and for a `list` that declared none — the project surface
    /// may omit it, and what the omission inherits is decided at compose
    /// time, which status does not do. Skipped in JSON when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    separator: Option<String>,
    /// Verbatim as written: a relative `path` value stays relative. `ocx inspect`
    /// and `ocx env` resolve it against the project root.
    value: String,
}

/// One tool binding, as the two files describe it.
///
/// Absence is the signal, matching the `binaries` convention in the inspect
/// closure ("key absent on the wire means undeclared"):
///
/// - both keys — declared in `ocx.toml` and locked.
/// - no `platform_digests` — declared but not yet locked (added since the last
///   `ocx lock`).
/// - no `declared` — locked but no longer declared (orphaned in a stale lock).
#[derive(Serialize, schemars::JsonSchema)]
pub struct ToolStatus {
    /// The `ocx.toml` value for this binding, verbatim (`ocx.sh/go-task:3`).
    #[serde(skip_serializing_if = "Option::is_none")]
    declared: Option<String>,
    /// EVERY platform leaf the lock records, not the host's, keyed by the
    /// canonical platform string; `ocx inspect` picks the host leaf.
    #[serde(skip_serializing_if = "Option::is_none")]
    platform_digests: Option<BTreeMap<String, ocx_oci::Digest>>,
    /// The `(platform key, digest)` leaf this host runs, picked by the matcher
    /// `ocx pull` and `ocx exec` use. `None` when unlocked. Plain view only.
    #[serde(skip)]
    host_leaf: Option<Selection<(String, String)>>,
    /// Whether the binding's `platforms` list leaves this host out, so no command uses it here.
    skipped: bool,
}

/// One group's declarations. `default` is a group like any other: the
/// top-level `[tools]` and `[env]` tables in `ocx.toml` ARE its tools and env.
#[derive(Serialize, schemars::JsonSchema)]
pub struct GroupStatus {
    /// The group's bindings, keyed by binding name.
    tools: BTreeMap<String, ToolStatus>,
    /// This scope's `[env]` table alone — never merged with another scope's.
    // Never merge: a merged view cannot show which scope declared a key.
    env: BTreeMap<String, EnvValueOut>,
}

/// Whether `ocx.lock` agrees with `ocx.toml`.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LockVerdict {
    /// The lock binds to `ocx.toml`: its stored `declaration_hash` matches,
    /// every entry names its declared repository, and its `[self]` table fits
    /// `use-version`.
    Current,
    /// The lock is present and readable but does not bind to `ocx.toml`: the
    /// lock `ocx pull` and `ocx exec` refuse.
    Stale,
    /// There is no verdict: no `ocx.lock` exists, or it could not be parsed
    /// (`message` says why).
    NoLock,
}

/// The `ocx.lock` header, plus whether the lock agrees with `ocx.toml`.
///
/// `present` and `current` are always emitted. The header fields are absent
/// when there is no lock — that is a valid state (nothing has run `ocx lock`
/// yet), not an error, so status reports it and exits 0. Same for a lock that
/// exists but cannot be parsed (an unsupported `lock_version`, a corrupt
/// file): `message` carries why, and the header fields stay absent.
// Never an error: status is the command reached for when the project is broken.
#[derive(Serialize, schemars::JsonSchema)]
pub struct LockStatus {
    /// Whether an `ocx.lock` exists beside `ocx.toml`.
    present: bool,
    /// Why the lock could not be parsed. Its presence IS the unreadable state
    /// — no separate boolean, which could only ever repeat what this key
    /// already says. The header fields and every binding's `platform_digests` are
    /// absent alongside it: nothing was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    /// Whether the lock binds to `ocx.toml`; `no_lock` when there is nothing
    /// readable to compare.
    current: LockVerdict,
    /// The lock file format version.
    #[serde(skip_serializing_if = "Option::is_none")]
    lock_version: Option<u8>,
    /// The hash stored in `ocx.lock`.
    #[serde(skip_serializing_if = "Option::is_none")]
    declaration_hash: Option<String>,
    /// The hash recomputed from `ocx.toml` — what the lock's stored hash would
    /// have to be for `current` to be `current`, so a consumer sees *why* it is
    /// `stale` without recomputing the project's canonicalization.
    ///
    /// Both hashes cover `[tools]`, `[group.*]`, each tool's `platforms` list
    /// and `required-platforms`. `[env]` and `[package.*]` are excluded by
    /// design, so an edit to either leaves `current` unchanged. Neither covers
    /// `use-version`: a `[self]` table that does not fit it makes `current`
    /// `stale` while the two hashes are equal.
    declaration_hash_expected: String,
    /// The ocx version that wrote the lock.
    #[serde(skip_serializing_if = "Option::is_none")]
    generated_by: Option<String>,
    /// When the lock was written; absent when its recorded time is not an RFC 3339 instant.
    #[serde(skip_serializing_if = "Option::is_none")]
    generated_at: Option<Timestamp>,
}

// Plain is a tree under `inspect`'s single-table exemption: groups × tools × env share no row shape.
/// Report emitted by `ocx status`.
///
/// `groups` and the maps inside it are key-sorted **objects** keyed by group
/// name, binding name and env key, not arrays.
#[derive(Serialize, schemars::JsonSchema)]
pub struct StatusReport {
    /// Absolute path of the `ocx.toml` this report describes.
    project: String,
    /// The `ocx.lock` header and whether it agrees with `ocx.toml`.
    lock: LockStatus,
    /// Every group's declarations, keyed by group name.
    groups: BTreeMap<String, GroupStatus>,
    /// `[package."<id>"]` resolve-time policy, keyed by the canonical author
    /// string. Reported here because it is excluded from `declaration_hash`,
    /// so nothing lock-derived can surface it.
    package_settings: BTreeMap<String, PackageSettingsOut>,
    /// `--verbose`: the plain view adds host digests and platform counts.
    #[serde(skip)]
    verbose: bool,
}

/// Per-package resolve-time policy from `[package."<id>"]`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PackageSettingsOut {
    /// Whether `no_patches` excludes the package from patch overlays.
    no_patches: bool,
}

/// The lock's advisory write time; status never fails on it, so an unparseable one is logged and omitted.
fn generated_at(recorded: &str) -> Option<Timestamp> {
    recorded
        .parse()
        .inspect_err(|error| log::warn!("ocx.lock generated_at {recorded:?} is not an RFC 3339 instant: {error}"))
        .ok()
}

fn env_out(env: &ProjectEnv) -> BTreeMap<String, EnvValueOut> {
    env.iter()
        .map(|(key, declared)| {
            (
                key.clone(),
                EnvValueOut {
                    kind: declared.kind,
                    separator: declared.separator.clone(),
                    value: declared.value.clone(),
                },
            )
        })
        .collect()
}

impl StatusReport {
    /// Project config and lock into the report; `lock` is `Ok(None)` when absent, `Err` when unparseable.
    ///
    /// `host` feeds `skipped` and the plain view's coverage mark; the JSON keeps every platform.
    pub fn new(
        project: &std::path::Path,
        config: &ProjectConfig,
        lock: Result<Option<&ProjectLock>, String>,
        host: &Platform,
    ) -> Self {
        let lock = match lock {
            Ok(lock) => lock,
            Err(error) => return Self::unreadable_lock(project, config, error, host),
        };
        let config_hash = config.declaration_hash_cached().to_string();

        // Seed declared groups first, so one with no lock entries still appears.
        let mut groups: BTreeMap<String, GroupStatus> = BTreeMap::new();
        groups.insert(
            ocx_project::DEFAULT_GROUP.to_owned(),
            GroupStatus {
                tools: declared_tools(&config.tools),
                env: env_out(&config.env),
            },
        );
        for (name, group) in &config.groups {
            groups.insert(
                name.clone(),
                GroupStatus {
                    tools: declared_tools(&group.tools),
                    env: env_out(&group.env),
                },
            );
        }

        // A locked binding no longer declared lands with `declared` absent: the orphan state.
        for locked in lock.map(|lock| lock.tools.as_slice()).unwrap_or_default() {
            let entry = groups.entry(locked.group.clone()).or_insert_with(|| GroupStatus {
                tools: BTreeMap::new(),
                env: BTreeMap::new(),
            });
            let tool = entry.tools.entry(locked.name.clone()).or_insert_with(|| ToolStatus {
                declared: None,
                platform_digests: None,
                host_leaf: None,
                skipped: false,
            });
            tool.host_leaf = Some(owned(ocx_project::lookup_host_leaf(&locked.platforms, host)));
            tool.platform_digests = Some(locked.platforms.clone());
        }

        let lock_status = match lock {
            Some(lock) => LockStatus {
                present: true,
                message: None,
                current: if lock.is_current(config) {
                    LockVerdict::Current
                } else {
                    LockVerdict::Stale
                },
                lock_version: Some(lock.metadata.lock_version as u8),
                declaration_hash: Some(lock.metadata.declaration_hash.clone()),
                declaration_hash_expected: config_hash,
                generated_by: Some(lock.metadata.generated_by.clone()),
                generated_at: generated_at(&lock.metadata.generated_at),
            },
            None => LockStatus {
                present: false,
                message: None,
                current: LockVerdict::NoLock,
                lock_version: None,
                declaration_hash: None,
                declaration_hash_expected: config_hash,
                generated_by: None,
                generated_at: None,
            },
        };

        mark_skipped(&mut groups, config, host);

        Self {
            project: project.display().to_string(),
            lock: lock_status,
            groups,
            package_settings: config
                .packages
                .iter()
                .map(|(identifier, settings)| (identifier.clone(), PackageSettingsOut::from(settings)))
                .collect(),
            verbose: false,
        }
    }
}

impl StatusReport {
    /// Render host digests and platform counts in the plain view.
    pub fn verbose(mut self, verbose: bool) -> Self {
        self.verbose = verbose;
        self
    }

    /// The lock did not parse: report the declaration in full and the lock as present, unreadable.
    fn unreadable_lock(project: &std::path::Path, config: &ProjectConfig, error: String, host: &Platform) -> Self {
        let mut groups: BTreeMap<String, GroupStatus> = BTreeMap::new();
        groups.insert(
            ocx_project::DEFAULT_GROUP.to_owned(),
            GroupStatus {
                tools: declared_tools(&config.tools),
                env: env_out(&config.env),
            },
        );
        for (name, group) in &config.groups {
            groups.insert(
                name.clone(),
                GroupStatus {
                    tools: declared_tools(&group.tools),
                    env: env_out(&group.env),
                },
            );
        }

        mark_skipped(&mut groups, config, host);

        Self {
            project: project.display().to_string(),
            lock: LockStatus {
                present: true,
                message: Some(error),
                current: LockVerdict::NoLock,
                lock_version: None,
                declaration_hash: None,
                declaration_hash_expected: config.declaration_hash_cached().to_string(),
                generated_by: None,
                generated_at: None,
            },
            groups,
            package_settings: config
                .packages
                .iter()
                .map(|(identifier, settings)| (identifier.clone(), PackageSettingsOut::from(settings)))
                .collect(),
            verbose: false,
        }
    }
}

impl From<&PackageSettings> for PackageSettingsOut {
    fn from(settings: &PackageSettings) -> Self {
        Self {
            no_patches: settings.no_patches,
        }
    }
}

fn owned(selection: Selection<(&ocx_oci::Digest, &str)>) -> Selection<(String, String)> {
    let owned = |(digest, key): (&ocx_oci::Digest, &str)| (key.to_owned(), digest.to_string());
    match selection {
        Selection::Found(leaf) => Selection::Found(owned(leaf)),
        Selection::Ambiguous(tied) => Selection::Ambiguous(tied.into_iter().map(owned).collect()),
        Selection::None => Selection::None,
    }
}

fn declared_tools(tools: &BTreeMap<String, ocx_oci::PackageRef>) -> BTreeMap<String, ToolStatus> {
    tools
        .iter()
        .map(|(binding, identifier)| {
            (
                binding.clone(),
                ToolStatus {
                    declared: Some(identifier.to_string()),
                    platform_digests: None,
                    host_leaf: None,
                    skipped: false,
                },
            )
        })
        .collect()
}

/// Sets [`ToolStatus::skipped`] for `host`; needs no lock.
fn mark_skipped(groups: &mut BTreeMap<String, GroupStatus>, config: &ProjectConfig, host: &Platform) {
    for (group, status) in groups {
        for (binding, tool) in &mut status.tools {
            tool.skipped = !config.needs(group, binding, host);
        }
    }
}

/// A plain-text tree node for `print_plain`.
struct Node {
    label: String,
    annotations: Vec<String>,
    children: Vec<Node>,
}

impl Node {
    fn leaf(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            annotations: Vec::new(),
            children: Vec::new(),
        }
    }

    fn with_annotation(mut self, annotation: impl Into<String>) -> Self {
        self.annotations.push(annotation.into());
        self
    }

    fn branch(label: impl Into<String>, children: Vec<Node>) -> Self {
        Self {
            label: label.into(),
            annotations: Vec::new(),
            children,
        }
    }
}

impl TreeItem for Node {
    fn label(&self, _theme: &Theme) -> String {
        self.label.clone()
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn annotations(&self, theme: &Theme) -> Vec<Annotation> {
        self.annotations
            .iter()
            .map(|text| Annotation::new(theme.note(text)))
            .collect()
    }
}

impl ToolStatus {
    /// Annotations for the plain row: only exceptional states, plus pins under `--verbose`.
    ///
    /// `lock_readable` gates "not locked": with no lock at all the lock line already says so.
    fn plain_annotations(&self, lock_readable: bool, verbose: bool) -> Vec<String> {
        let mut notes = Vec::new();
        if self.declared.is_none() {
            notes.push("orphaned in ocx.lock".to_owned());
        }
        if self.skipped {
            notes.push("skipped on this platform".to_owned());
        }
        match &self.host_leaf {
            // The host leaf of a skipped tool is never used.
            Some(_) if self.skipped => {}
            None if lock_readable => notes.push("not locked".to_owned()),
            None => {}
            Some(Selection::None) => notes.push("not locked for this platform".to_owned()),
            Some(Selection::Ambiguous(_)) => notes.push("ambiguous for this platform".to_owned()),
            Some(Selection::Found((key, digest))) if verbose => notes.push(format!("{key}: {digest}")),
            Some(Selection::Found(_)) => {}
        }
        if verbose && let Some(platforms) = &self.platform_digests {
            let count = platforms.len();
            notes.push(format!("{count} platform{}", if count == 1 { "" } else { "s" }));
        }
        notes
    }
}

impl GroupStatus {
    fn is_empty(&self) -> bool {
        self.tools.is_empty() && self.env.is_empty()
    }

    /// One row per binding (name and reference in aligned columns), then one per env key.
    fn plain_rows(&self, lock_readable: bool, verbose: bool) -> Vec<Node> {
        let width = self
            .tools
            .keys()
            .map(|binding| binding.chars().count())
            .max()
            .unwrap_or(0);
        let tools = self.tools.iter().map(|(binding, tool)| {
            let declared = tool.declared.as_deref().unwrap_or("(not declared)");
            let mut node = Node::leaf(format!("{binding:<width$}  {declared}"));
            node.annotations = tool.plain_annotations(lock_readable, verbose);
            node
        });
        let env = self.env.iter().map(|(key, value)| {
            Node::leaf(format!("env {key} = {}", value.value)).with_annotation(value.kind.to_string())
        });
        tools.chain(env).collect()
    }
}

impl Printable for StatusReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "StatusReport";

    fn print_plain(&self, data: &DataInterface) {
        let lock_label = match (self.lock.present, self.lock.message.as_deref(), self.lock.current) {
            (false, _, _) => "lock: absent (run `ocx lock`)".to_owned(),
            (true, Some(error), _) => format!("lock: unreadable ({error})"),
            (true, _, LockVerdict::Current) => "lock: current".to_owned(),
            (true, _, _) => "lock: stale (does not match ocx.toml; run `ocx lock`)".to_owned(),
        };
        let lock_readable = self.lock.present && self.lock.message.is_none();
        let mut sections = vec![Node::leaf(lock_label)];

        let shown: Vec<_> = self.groups.iter().filter(|(_, group)| !group.is_empty()).collect();
        if let [(_, group)] = shown.as_slice() {
            sections.extend(group.plain_rows(lock_readable, self.verbose));
        } else {
            for (name, group) in shown {
                sections.push(Node::branch(
                    format!("group {name}"),
                    group.plain_rows(lock_readable, self.verbose),
                ));
            }
        }

        for (identifier, settings) in &self.package_settings {
            sections.push(
                Node::leaf(format!("package {identifier}"))
                    .with_annotation(format!("no-patches = {}", settings.no_patches)),
            );
        }

        data.print_tree(&Node::branch(self.project.clone(), sections));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An unparseable advisory write time is omitted, never an error.
    #[test]
    fn generated_at_omits_an_unparseable_instant() {
        assert!(generated_at("garbage").is_none());
    }

    // ── separator field (W-10) ─────────────────────────────────────────────
    //
    // Driven through a real `ProjectEnv`, not a hand-built `EnvValueOut`: the
    // thing worth pinning is that a separator declared in `ocx.toml` reaches
    // the report, which a stubbed report value cannot show.

    /// Parse a `[env]` table the way `ocx.toml` loading does, then project it
    /// through the report's own mapping.
    fn declared(source: serde_json::Value) -> BTreeMap<String, EnvValueOut> {
        let env: ProjectEnv = serde_json::from_value(source).expect("the fixture must parse as an [env] table");
        env_out(&env)
    }

    #[test]
    fn list_value_serializes_type_and_separator_when_present() {
        let reported = declared(serde_json::json!({
            "GODEBUG": { "type": "list", "separator": ",", "value": "gctrace=1" }
        }));
        let json = serde_json::to_string(&reported).expect("serializes");
        assert!(json.contains(r#""kind":"list""#), "kind must serialize as list: {json}");
        assert!(
            json.contains(r#""separator":",""#),
            "the declared separator must reach the report: {json}"
        );
    }

    #[test]
    fn constant_and_path_values_omit_the_separator_field() {
        let reported = declared(serde_json::json!({
            "CI": "1",
            "TOOLS": { "type": "path", "value": "bin" }
        }));
        let json = serde_json::to_string(&reported).expect("serializes");
        assert!(
            !json.contains("\"separator\""),
            "a non-list value must omit separator entirely: {json}"
        );
    }

    /// A `list` entry that declared no separator reports none — the value it
    /// will inherit is settled at compose time, which status does not run.
    #[test]
    fn list_value_without_a_declared_separator_omits_the_field() {
        let reported = declared(serde_json::json!({
            "GODEBUG": { "type": "list", "value": "gctrace=1" }
        }));
        let json = serde_json::to_string(&reported).expect("serializes");
        assert!(json.contains(r#""kind":"list""#), "kind must serialize as list: {json}");
        assert!(
            !json.contains("\"separator\""),
            "an undeclared separator must not be invented: {json}"
        );
    }

    /// Regression: a lock pinning only `linux/amd64` serves a glibc host, so
    /// status must not claim the host is uncovered. Same matcher as `ocx exec`.
    #[test]
    fn a_bare_platform_leaf_covers_a_libc_tagged_host() {
        let config =
            ProjectConfig::from_toml_str("[tools]\nlychee = \"ocx.sh/lychee/lychee:0\"\n").expect("parse ocx.toml");
        let lock = ProjectLock::from_toml_str(&format!(
            "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\n\
             declaration_hash = \"{hash}\"\n\
             generated_by = \"ocx 0.5.8\"\ngenerated_at = \"2026-08-27T00:00:00Z\"\n\n\
             [[tool]]\nname = \"lychee\"\ngroup = \"default\"\nrepository = \"ocx.sh/lychee/lychee\"\n\n\
             [tool.platforms]\n\"linux/amd64\" = \"sha256:{leaf}\"\n",
            hash = config.declaration_hash_cached(),
            leaf = "1".repeat(64),
        ))
        .expect("parse lock");
        let report = |host: &str| {
            let host: Platform = host.parse().expect("platform");
            StatusReport::new(std::path::Path::new("/project"), &config, Ok(Some(&lock)), &host)
        };

        let glibc = report("linux/amd64+libc.glibc");
        let tool = &glibc.groups["default"].tools["lychee"];
        assert!(
            matches!(&tool.host_leaf, Some(Selection::Found((key, _))) if key == "linux/amd64"),
            "the bare linux/amd64 leaf must cover a glibc host"
        );
        assert!(
            tool.plain_annotations(true, false).is_empty(),
            "a covered binding carries no mark"
        );

        let darwin = report("darwin/arm64");
        assert_eq!(
            darwin.groups["default"].tools["lychee"].plain_annotations(true, false),
            ["not locked for this platform"],
            "a genuinely uncovered host is still marked"
        );
    }

    /// `ocx pull` refuses a lock entry naming another repository under a fresh
    /// hash, so status must not call that lock current.
    #[test]
    fn a_lock_entry_naming_another_repository_is_not_current() {
        let config = ProjectConfig::from_toml_str("[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse ocx.toml");
        let lock = ProjectLock::from_toml_str(&format!(
            "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\n\
             declaration_hash = \"{hash}\"\n\
             generated_by = \"ocx 0.5.8\"\ngenerated_at = \"2026-08-27T00:00:00Z\"\n\n\
             [[tool]]\nname = \"cmake\"\ngroup = \"default\"\nrepository = \"ghcr.io/cmake\"\n\n\
             [tool.platforms]\n\"linux/amd64\" = \"sha256:{leaf}\"\n",
            hash = config.declaration_hash_cached(),
            leaf = "1".repeat(64),
        ))
        .expect("parse lock");

        let host: Platform = "linux/amd64".parse().expect("platform");
        let report = StatusReport::new(std::path::Path::new("/project"), &config, Ok(Some(&lock)), &host);
        assert_eq!(report.lock.current, LockVerdict::Stale);
        assert_eq!(
            report.lock.declaration_hash.as_deref(),
            Some(report.lock.declaration_hash_expected.as_str()),
            "the fixture's hash matches; only the repository drifts"
        );
    }

    /// A `[self]` that does not fit `use-version` is stale although both hashes are equal: neither covers it.
    #[test]
    fn a_lock_whose_self_does_not_fit_is_stale_under_equal_hashes() {
        let config = ProjectConfig::from_toml_str("use-version = \"0.9\"\n[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n")
            .expect("parse ocx.toml");
        let lock = ProjectLock::from_toml_str(&format!(
            "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\n\
             declaration_hash = \"{hash}\"\n\
             generated_by = \"ocx 0.7.0\"\ngenerated_at = \"2026-12-01T00:00:00Z\"\n\n\
             [self]\ndeclared = \"0.8\"\nversion = \"0.8.3\"\ndigest = \"sha256:{digest}\"\n\n\
             [[tool]]\nname = \"cmake\"\ngroup = \"default\"\nrepository = \"ocx.sh/cmake\"\n\n\
             [tool.platforms]\n\"linux/amd64\" = \"sha256:{digest}\"\n",
            hash = config.declaration_hash_cached(),
            digest = "1".repeat(64),
        ))
        .expect("parse lock");

        let host: Platform = "linux/amd64".parse().expect("platform");
        let report = StatusReport::new(std::path::Path::new("/project"), &config, Ok(Some(&lock)), &host);
        assert_eq!(report.lock.current, LockVerdict::Stale);
        assert_eq!(
            report.lock.declaration_hash.as_deref(),
            Some(report.lock.declaration_hash_expected.as_str())
        );
    }

    #[test]
    fn a_project_without_a_lock_reports_no_lock_with_the_key_present() {
        let config = ProjectConfig::from_toml_str("[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse ocx.toml");
        let host: Platform = "linux/amd64".parse().expect("platform");
        let report = StatusReport::new(std::path::Path::new("/project"), &config, Ok(None), &host);
        assert_eq!(report.lock.current, LockVerdict::NoLock);
        let json = serde_json::to_value(&report.lock).expect("serialize");
        assert_eq!(json["current"], "no_lock");
    }

    #[test]
    fn a_tool_listed_for_another_platform_is_marked_skipped_without_a_lock() {
        let config = ProjectConfig::from_toml_str(
            "[tools]\ncmake = { package = \"ocx.sh/cmake:3.28\", platforms = [\"darwin\"] }\nninja = \"ocx.sh/ninja:1\"\n",
        )
        .expect("parse ocx.toml");
        let host: Platform = "linux/amd64".parse().expect("platform");
        let report = StatusReport::new(std::path::Path::new("/project"), &config, Ok(None), &host);
        let json = serde_json::to_value(&report.groups).expect("serialize");
        assert_eq!(json["default"]["tools"]["cmake"]["skipped"], true);
        assert_eq!(json["default"]["tools"]["ninja"]["skipped"], false);
    }

    #[test]
    fn an_unreadable_lock_names_why_under_message() {
        let config = ProjectConfig::from_toml_str("[tools]\ncmake = \"ocx.sh/cmake:3.28\"\n").expect("parse ocx.toml");
        let host: Platform = "linux/amd64".parse().expect("platform");
        let report = StatusReport::new(
            std::path::Path::new("/project"),
            &config,
            Err("corrupt".to_owned()),
            &host,
        );
        let json = serde_json::to_value(&report.lock).expect("serialize");
        assert_eq!(json["message"], "corrupt");
        assert!(json.get("error").is_none());
        assert_eq!(json["current"], "no_lock");
    }
}
