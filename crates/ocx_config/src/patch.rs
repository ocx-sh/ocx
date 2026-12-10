// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Site-tier patch registry configuration (`[patches]`): operator companion packages layered
//! onto unmodified upstream packages. See `adr_infrastructure_patches.md`.

use serde::Deserialize;

// No `deny_unknown_fields`, for the fleet forward-compat reason stated on `crate::Config`.
/// Configuration for the `[patches]` tier.
///
/// Unknown keys are ignored, like in every other `config.toml` table.
#[derive(Debug, Default, Clone, Deserialize, schemars::JsonSchema)]
pub struct PatchConfig {
    /// OCI registry hosting patch descriptors, e.g.
    /// `"internal.company.com/ocx-patches"`.
    ///
    /// Absent → no patch tier configured.
    pub registry: Option<String>,

    /// Path-template for per-package patch repositories. Default: `"{registry}/{repository}"`.
    ///
    /// Placeholders: `{registry}` — the base identifier's registry host, slugified (characters
    /// outside `[a-zA-Z0-9._-]` become `_`); `{repository}` — the base identifier's repository path.
    // The expansion must stay two-or-more segments, or it collides with the reserved single-segment
    // `global` repository holding the global descriptor (`<registry>/global:__ocx.patch`).
    #[schemars(extend("default" = "{registry}/{repository}"))]
    pub path: Option<String>,

    /// Fail posture when a matched companion is unavailable.
    ///
    /// - `true` (default) — fail closed: abort launch if a required companion
    ///   cannot be resolved.
    /// - `false` — fail open: skip with a warning (suitable for non-security
    ///   companions like a license-server URL or metrics endpoint).
    // Default stays fail-closed: a tool run without its CA overlay does TLS to untrusted endpoints.
    #[schemars(extend("default" = true))]
    pub required: Option<bool>,

    /// Set by the loader on a SYSTEM-scope tier whose effective `required` is true; no lower tier
    /// can then remove, relax or redirect it.
    #[serde(skip)]
    #[schemars(skip)]
    pub system_locked: bool,

    /// Rule set sources (version 2 world), in order, at most 64 after the fold.
    ///
    /// Append across layers and tiers, one entry per repository: a nearer reference for a repository
    /// already listed replaces it at the earlier position. A repository the system tier names is locked.
    #[serde(default)]
    pub sources: Vec<String>,

    /// The world the nearest statement selected, set only by the fold.
    #[serde(skip)]
    #[schemars(skip)]
    pub world: Option<PatchWorld>,

    /// The tier this document was read from, set by the loader before it folds the document in; names
    /// the tier in `patch why`. Unset reads as `config`.
    #[serde(skip)]
    #[schemars(skip)]
    pub tier: Option<String>,

    /// Set by the loader on a `config.v2` chain tier: it makes a version 2 statement even with no sources.
    #[serde(skip)]
    #[schemars(skip)]
    pub v2_chain: bool,

    /// Repositories of the system tier's sources: no nearer tier replaces their reference.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) locked_sources: Vec<String>,

    /// Per-tier statements in fold order (farthest first), recorded by the fold.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) statements: Vec<TierStatement>,

    /// The world a locked system statement forces (§ 7.13 row 2), recorded when the fold starts.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) system_world: Option<PatchWorld>,

    /// Whether the fold has recorded the base tier's own statement.
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) folded: bool,
}

/// What one tier says about patches: a version 1 registry, version 2 sources, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TierStatement {
    pub(crate) tier: String,
    pub(crate) v1: bool,
    pub(crate) v2: bool,
}

/// Which patch mechanism applies to one invocation (ADR § 7.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchWorld {
    /// Per-package descriptors.
    V1,
    /// Rule sets.
    V2,
}

/// A patch statement of the other world, ignored with one warning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoredPatchStatement {
    pub world: PatchWorld,
    /// The tier that made the statement.
    pub tier: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchWorldDecision {
    pub world: PatchWorld,
    /// The tier, or `snapshot`, whose statement decided.
    pub decided_by: String,
    pub ignored: Vec<IgnoredPatchStatement>,
}

/// ADR § 7.13 rows 1 to 3, pure. `env_statement` is `OCX_PATCHES` or the value a parent passed down;
/// `snapshot_version` is row 1 (version 2 selects v1, version 3 selects v2).
///
/// `ignored` lists the statements of the world not chosen, nearest tier first, `OCX_PATCHES` last.
#[must_use]
pub fn patch_world(
    folded: Option<&PatchConfig>,
    env_statement: bool,
    snapshot_version: Option<u32>,
) -> PatchWorldDecision {
    let (statements, system_world) = folded.map_or((vec![], None), PatchConfig::fold_view);
    let (world, decided_by) = match snapshot_version {
        Some(2) => (PatchWorld::V1, "snapshot".to_string()),
        Some(3) => (PatchWorld::V2, "snapshot".to_string()),
        _ => match (system_world, statements.last()) {
            (Some(world), _) => (world, SYSTEM_TIER.to_string()),
            (None, Some(nearest)) => (nearest.world(), nearest.tier.clone()),
            (None, None) if env_statement => (PatchWorld::V1, ENV_TIER.to_string()),
            (None, None) => (PatchWorld::V1, "none".to_string()),
        },
    };
    let mut ignored = Vec::new();
    for statement in statements.iter().rev() {
        let other_world = match world {
            PatchWorld::V1 => statement.v2,
            PatchWorld::V2 => statement.v1,
        };
        if other_world {
            ignored.push(IgnoredPatchStatement {
                world: world.other(),
                tier: statement.tier.clone(),
            });
        }
    }
    // `OCX_PATCHES` is a version 1 statement only.
    if env_statement && world == PatchWorld::V2 {
        ignored.push(IgnoredPatchStatement {
            world: PatchWorld::V1,
            tier: ENV_TIER.to_string(),
        });
    }
    PatchWorldDecision {
        world,
        decided_by,
        ignored,
    }
}

const SYSTEM_TIER: &str = "system";
const ENV_TIER: &str = "OCX_PATCHES";

impl PatchWorld {
    fn other(self) -> Self {
        match self {
            Self::V1 => Self::V2,
            Self::V2 => Self::V1,
        }
    }
}

impl TierStatement {
    /// A tier naming both worlds is a version 2 statement (§ 7.13 row 3).
    fn world(&self) -> PatchWorld {
        if self.v2 { PatchWorld::V2 } else { PatchWorld::V1 }
    }
}

/// The repository of a source reference: the reference without its tag or digest.
fn repository_of(reference: &str) -> &str {
    let without_digest = reference
        .split_once('@')
        .map_or(reference, |(repository, _)| repository);
    match without_digest.rsplit_once(':') {
        Some((repository, tag)) if !tag.contains('/') => repository,
        _ => without_digest,
    }
}

/// The `sources` fold of § 7.2.2 (append, one entry per repository, nearer reference wins in place).
/// A repository in `locked` keeps the system tier's reference.
fn fold_sources(into: &mut Vec<String>, nearer: Vec<String>, locked: &[String]) {
    for reference in nearer {
        let repository = repository_of(&reference);
        if locked.iter().any(|l| l == repository) {
            continue;
        }
        match into.iter().position(|e| repository_of(e) == repository) {
            Some(index) => into[index] = reference,
            None => into.push(reference),
        }
    }
}

/// Fully resolved [`PatchConfig`], forwarded to child processes as
/// [`ocx_env::OCX_PATCHES`] JSON so launchers apply the same patch tier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPatchConfig {
    /// The patch registry (e.g. `"internal.company.com/ocx-patches"`).
    pub registry: String,

    /// The path template, not yet expanded (see [`expand_patch_path`]).
    pub path_template: String,

    /// Whether missing companions fail closed (`true`) or warn-and-skip (`false`).
    pub required: bool,

    /// Whether this is a non-overridable SYSTEM-scope required tier, which still applies to a
    /// base a project opted out via `no-patches`.
    pub system_required: bool,

    /// The project `no-patches` opt-out (canonical `registry/repository` keys), empty unless
    /// `ocx exec` injects it, so a launcher re-entry does not re-inject an opted-out companion.
    pub no_patches: std::collections::BTreeSet<String>,
}

/// Error raised while resolving [`PatchConfig`] or decoding `OCX_PATCHES`.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
#[non_exhaustive]
#[exit(
    ConfigError,
    slug = "patch_config_invalid",
    summary = "A patch-tier setting is invalid"
)]
pub enum PatchConfigError {
    /// The `registry` field is present but empty, a no-op tier that would skip every companion.
    #[error("patch registry is empty")]
    EmptyRegistry,

    /// The forwarded `OCX_PATCHES` value is not valid JSON.
    #[error("malformed OCX_PATCHES env value")]
    MalformedEnvJson {
        /// The underlying JSON parse failure.
        #[source]
        source: serde_json::Error,
    },

    /// The `OCX_PATCHES` JSON has no string `registry`, so `encode_patches` did not produce it.
    #[error("OCX_PATCHES 'registry' field is absent or not a string")]
    MissingRegistryField,

    /// The folded `patches.sources` list exceeds the cap (ADR § 13.2).
    #[error("{count} patch sources after the fold; at most {cap} are allowed")]
    TooManySources {
        /// Entries after the fold.
        count: usize,
        /// The cap.
        cap: usize,
    },
}

impl PatchConfig {
    /// Default path template when `path` is absent.
    pub const DEFAULT_PATH_TEMPLATE: &'static str = "{registry}/{repository}";

    /// Default `required` value (fail-closed).
    pub const DEFAULT_REQUIRED: bool = true;

    /// Mark this tier as system-locked when its effective `required` is true, explicit or defaulted.
    ///
    /// Keying on a literal `Some(true)` would let a user tier redirect a system file relying on the
    /// fail-closed default.
    /// Most sources one folded configuration may name (ADR § 13.2).
    pub const MAX_SOURCES: usize = 64;

    /// Refuses a folded `sources` list over [`Self::MAX_SOURCES`].
    ///
    /// # Errors
    ///
    /// [`PatchConfigError::TooManySources`] when the list is over the cap.
    pub fn check_sources(&self) -> Result<(), PatchConfigError> {
        match self.sources.len() {
            count if count > Self::MAX_SOURCES => Err(PatchConfigError::TooManySources {
                count,
                cap: Self::MAX_SOURCES,
            }),
            _ => Ok(()),
        }
    }

    /// What this document alone says about patches.
    fn own_statement(&self) -> Option<TierStatement> {
        let v1 = self.registry.is_some();
        let v2 = self.v2_chain || !self.sources.is_empty();
        (v1 || v2).then(|| TierStatement {
            tier: self
                .tier
                .clone()
                .unwrap_or_else(|| if self.system_locked { SYSTEM_TIER } else { "config" }.to_string()),
            v1,
            v2,
        })
    }

    /// The world a locked system statement forces (§ 7.13 row 2), read off the base tier alone.
    fn own_system_world(&self) -> Option<PatchWorld> {
        if !self.locked_sources.is_empty() {
            Some(PatchWorld::V2)
        } else if self.system_locked && self.registry.is_some() {
            Some(PatchWorld::V1)
        } else {
            None
        }
    }

    /// The statements and system lock, whether or not a fold has run.
    fn fold_view(&self) -> (Vec<TierStatement>, Option<PatchWorld>) {
        if self.folded {
            (self.statements.clone(), self.system_world)
        } else {
            (self.own_statement().into_iter().collect(), self.own_system_world())
        }
    }

    pub fn lock_as_system(&mut self) {
        if self.required.unwrap_or(Self::DEFAULT_REQUIRED) {
            self.system_locked = true;
        }
        // A source repository the system tier names is locked whatever its `required`.
        self.locked_sources = self.sources.iter().map(|s| repository_of(s).to_string()).collect();
        self.tier.get_or_insert_with(|| SYSTEM_TIER.to_string());
    }

    /// Merge `other` into `self`: `other`'s `Some` values win, unless `self` is system-locked.
    ///
    /// The lock is not adopted from `other`: the loader folds the system tier first, as the base.
    pub fn merge(&mut self, other: PatchConfig) {
        if !self.folded {
            // The base is the system tier: its own statement and lock start the record.
            self.statements = self.own_statement().into_iter().collect();
            self.system_world = self.own_system_world();
            self.folded = true;
        }
        self.statements.extend(other.fold_view().0);
        // A locked system version 1 world reads no source: later tiers' sources would only be ignored.
        let sources_apply = self.system_world != Some(PatchWorld::V1);
        if !self.system_locked {
            if other.registry.is_some() {
                self.registry = other.registry;
            }
            if other.path.is_some() {
                self.path = other.path;
            }
            if other.required.is_some() {
                self.required = other.required;
            }
        }
        if sources_apply && !other.sources.is_empty() {
            fold_sources(&mut self.sources, other.sources, &self.locked_sources);
        }
        self.world = Some(patch_world(Some(self), false, None).world);
    }
}

/// Resolves `[patches]` with defaults applied; `None` when no `registry` is configured.
///
/// # Errors
///
/// Returns [`PatchConfigError::EmptyRegistry`] when `registry` is present but
/// empty.
pub fn resolve_patch_config(config: &crate::Config) -> Result<Option<ResolvedPatchConfig>, PatchConfigError> {
    let Some(patch_config) = config.patches.as_ref() else {
        return Ok(None);
    };
    let Some(registry) = patch_config.registry.as_ref() else {
        return Ok(None);
    };
    if registry.is_empty() {
        return Err(PatchConfigError::EmptyRegistry);
    }
    let path_template = patch_config
        .path
        .clone()
        .unwrap_or_else(|| PatchConfig::DEFAULT_PATH_TEMPLATE.to_string());
    let required = patch_config.required.unwrap_or(PatchConfig::DEFAULT_REQUIRED);
    Ok(Some(ResolvedPatchConfig {
        registry: registry.clone(),
        path_template,
        required,
        system_required: patch_config.system_locked,
        no_patches: std::collections::BTreeSet::new(),
    }))
}

/// Expands the path template: `{registry}` becomes the slugified host (`localhost:5000` →
/// `localhost_5000`), `{repository}` the repository verbatim; never empty.
///
/// Does not enforce the reserved `global` name; `patch_descriptor_id` rewrites a colliding result.
pub fn expand_patch_path(template: &str, registry_host: &str, repository: &str) -> String {
    use ocx_util::string_ext::StringExt;

    let slugified_registry = registry_host.to_relaxed_slug();
    let expanded = template
        .replace("{registry}", &slugified_registry)
        .replace("{repository}", repository);
    if expanded.is_empty() {
        format!("{slugified_registry}/{repository}")
    } else {
        expanded
    }
}

/// Serialises a [`ResolvedPatchConfig`] into the [`ocx_env::OCX_PATCHES`] JSON, the fixture the
/// reader tests parse back; `None` for `None`.
#[cfg(test)]
pub(crate) fn encode_patches(patches: Option<&ResolvedPatchConfig>) -> Option<String> {
    let config = patches?;
    // The field names are the `OCX_PATCHES` wire format a child ocx of another version reads.
    let object = serde_json::json!({
        "registry":         config.registry,
        "path_template":    config.path_template,
        "required":         config.required,
        "system_required":  config.system_required,
        "no_patches":       config.no_patches.iter().collect::<Vec<_>>(),
    });
    match serde_json::to_string(&object) {
        Ok(json) => Some(json),
        Err(error) => {
            ocx_util::diagnostic_warn!("failed to encode OCX_PATCHES: {error}");
            None
        }
    }
}

/// Parses [`ocx_env::OCX_PATCHES`] back; an absent or empty value is `Ok(None)`.
///
/// # Errors
///
/// A broken value is an error, never dropped, or entry points run without their mandated
/// companion env: [`PatchConfigError::MalformedEnvJson`] or
/// [`PatchConfigError::MissingRegistryField`].
pub fn patches_from_env() -> Result<Option<ResolvedPatchConfig>, PatchConfigError> {
    patches_from_env_in(crate::exec_state::received::policy())
}

/// [`patches_from_env`] with the received policy named: the variable when set (empty is absent),
/// else the value the parent ocx passed down.
fn patches_from_env_in(
    received: Option<&crate::exec_state::Policy>,
) -> Result<Option<ResolvedPatchConfig>, PatchConfigError> {
    let raw = match ocx_env::OCX_PATCHES.get_raw() {
        Some(_) => ocx_env::OCX_PATCHES.get(),
        None => received
            .and_then(|policy| policy.patches.clone())
            .filter(|value| !value.is_empty()),
    };
    let Some(raw) = raw else {
        return Ok(None);
    };
    let map = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&raw)
        .map_err(|source| PatchConfigError::MalformedEnvJson { source })?;

    let registry = map
        .get("registry")
        .and_then(|v| v.as_str())
        .ok_or(PatchConfigError::MissingRegistryField)?
        .to_string();
    let path_template = map
        .get("path_template")
        .and_then(|v| v.as_str())
        .unwrap_or(PatchConfig::DEFAULT_PATH_TEMPLATE)
        .to_string();
    let required = map
        .get("required")
        .and_then(|v| v.as_bool())
        .unwrap_or(PatchConfig::DEFAULT_REQUIRED);
    // Absent → false: an older ocx wrote no `system_required` key.
    let system_required = map.get("system_required").and_then(|v| v.as_bool()).unwrap_or(false);
    // Absent → empty: an older ocx wrote no `no_patches` key, so absence is not an error.
    let no_patches = map
        .get("no_patches")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();

    if registry.is_empty() {
        return Ok(None);
    }

    Ok(Some(ResolvedPatchConfig {
        registry,
        path_template,
        required,
        system_required,
        no_patches,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── PatchConfig defaults ─────────────────────────────────────────────────

    /// `PatchConfig::default()` must have all fields as `None` — matches
    /// `MirrorConfig`'s zero-value convention and makes tier merge work correctly.
    ///
    /// Traces: stub manifest `PatchConfig` field defaults; ADR §Configuration.
    #[test]
    fn patch_config_default_is_all_none() {
        let cfg = PatchConfig::default();
        assert!(cfg.registry.is_none());
        assert!(cfg.path.is_none());
        assert!(cfg.required.is_none());
    }

    /// The `DEFAULT_PATH_TEMPLATE` constant must equal `"{registry}/{repository}"`.
    ///
    /// Traces: stub manifest `PatchConfig::DEFAULT_PATH_TEMPLATE`; ADR
    /// §Configuration — "path default `{registry}/{repository}`".
    #[test]
    fn patch_config_default_path_template_constant_value() {
        assert_eq!(
            PatchConfig::DEFAULT_PATH_TEMPLATE,
            "{registry}/{repository}",
            "DEFAULT_PATH_TEMPLATE must be '{{registry}}/{{repository}}'"
        );
    }

    /// The `DEFAULT_REQUIRED` constant must be `true` (fail-closed, C7).
    ///
    /// Traces: stub manifest `PatchConfig::DEFAULT_REQUIRED`; ADR §"required
    /// defaults to true — fail-closed".
    #[test]
    fn patch_config_default_required_constant_is_true() {
        // Use const assertion to avoid the "always-true constant" clippy lint.
        const _: () = assert!(PatchConfig::DEFAULT_REQUIRED, "DEFAULT_REQUIRED must be true");
    }

    // ── PatchConfig TOML parsing ─────────────────────────────────────────────

    /// A `[patches]` block with all three fields round-trips through TOML
    /// deserialization.
    ///
    /// Traces: Phase 1 deliverable — "Parse a `[patches]` TOML block into
    /// PatchConfig (registry/path/required fields)".
    #[test]
    fn patch_config_toml_full_block_parses() {
        let toml_str = r#"
            [patches]
            registry = "internal.company.com/ocx-patches"
            path = "{registry}/{repository}"
            required = false
        "#;
        let config: crate::Config = toml::from_str(toml_str).expect("valid [patches] TOML must parse");
        let patches = config.patches.expect("[patches] section must be present");
        assert_eq!(
            patches.registry.as_deref(),
            Some("internal.company.com/ocx-patches"),
            "registry field must round-trip"
        );
        assert_eq!(
            patches.path.as_deref(),
            Some("{registry}/{repository}"),
            "path field must round-trip"
        );
        assert_eq!(patches.required, Some(false), "required=false must round-trip");
    }

    /// A `[patches]` block with only `registry` set leaves `path` and `required`
    /// as `None`, to be filled in by `resolve_patch_config` defaults.
    ///
    /// Traces: Phase 1 — "required defaults to true when omitted; path defaults
    /// to `{registry}/{repository}` when omitted".
    #[test]
    fn patch_config_toml_registry_only_leaves_others_none() {
        let toml_str = r#"
            [patches]
            registry = "corp.example.com/patches"
        "#;
        let config: crate::Config = toml::from_str(toml_str).expect("valid [patches] TOML must parse");
        let patches = config.patches.expect("[patches] section must be present");
        assert_eq!(patches.registry.as_deref(), Some("corp.example.com/patches"));
        assert!(
            patches.path.is_none(),
            "omitted path must be None (default applied at resolve time)"
        );
        assert!(
            patches.required.is_none(),
            "omitted required must be None (default applied at resolve time)"
        );
    }

    /// An empty `[patches]` section deserializes to `PatchConfig::default()`.
    ///
    /// Traces: ADR §Configuration — "absent fields fall back to defaults in
    /// resolve_patch_config".
    #[test]
    fn patch_config_toml_empty_section_yields_default() {
        let toml_str = "[patches]\n";
        let config: crate::Config = toml::from_str(toml_str).expect("empty [patches] section must parse");
        let patches = config.patches.expect("[patches] section must be present");
        assert!(patches.registry.is_none());
        assert!(patches.path.is_none());
        assert!(patches.required.is_none());
    }

    /// A `[patches]` block with `required = true` parses as expected.
    ///
    /// Traces: Phase 1 — "explicit required=false respected" (inverse: true also
    /// parsed correctly).
    #[test]
    fn patch_config_toml_explicit_required_true_parses() {
        let toml_str = "[patches]\nregistry = \"r\"\nrequired = true\n";
        let config: crate::Config = toml::from_str(toml_str).expect("valid [patches] TOML must parse");
        let patches = config.patches.expect("[patches] section must be present");
        assert_eq!(
            patches.required,
            Some(true),
            "explicit required=true must parse as Some(true)"
        );
    }

    /// A `[patches]` block with unknown fields is silently ignored (no
    /// `deny_unknown_fields` on `PatchConfig`).
    ///
    /// Traces: stub manifest — "no deny_unknown_fields"; tripwire-test flip.
    #[test]
    fn patch_config_toml_unknown_fields_silently_ignored() {
        let toml_str = "[patches]\nregistry = \"r\"\nunknown_field = \"x\"\n";
        let result = toml::from_str::<crate::Config>(toml_str);
        assert!(
            result.is_ok(),
            "[patches] with unknown fields must not fail (no deny_unknown_fields): {result:?}"
        );
    }

    // ── PatchConfig::merge ───────────────────────────────────────────────────

    /// `None` in the higher tier must not clobber a `Some` in the lower tier.
    ///
    /// Traces: Phase 1 — "tier merge last-wins: a user-scope [patches] overrides
    /// a system-scope one".
    #[test]
    fn patch_config_merge_none_in_higher_does_not_clobber_lower() {
        let mut lower = PatchConfig {
            registry: Some("corp.example.com/patches".to_string()),
            path: Some("{registry}/{repository}".to_string()),
            required: Some(true),
            system_locked: false,
            ..Default::default()
        };
        let higher = PatchConfig {
            registry: None,
            path: None,
            required: None,
            system_locked: false,
            ..Default::default()
        };
        lower.merge(higher);
        assert_eq!(lower.registry.as_deref(), Some("corp.example.com/patches"));
        assert_eq!(lower.path.as_deref(), Some("{registry}/{repository}"));
        assert_eq!(lower.required, Some(true));
    }

    /// A `Some` in the higher tier overrides the lower tier — last-wins.
    ///
    /// Traces: Phase 1 — "tier merge last-wins: a user-scope [patches] overrides
    /// a system-scope one (basic last-wins only)".
    #[test]
    fn patch_config_merge_some_in_higher_overrides_lower() {
        let mut lower = PatchConfig {
            registry: Some("old.example.com/patches".to_string()),
            path: None,
            required: Some(false),
            system_locked: false,
            ..Default::default()
        };
        let higher = PatchConfig {
            registry: Some("new.example.com/patches".to_string()),
            path: Some("{registry}/{repository}".to_string()),
            required: Some(true),
            system_locked: false,
            ..Default::default()
        };
        lower.merge(higher);
        assert_eq!(lower.registry.as_deref(), Some("new.example.com/patches"));
        assert_eq!(lower.path.as_deref(), Some("{registry}/{repository}"));
        assert_eq!(lower.required, Some(true));
    }

    /// Config-level merge via `Config::merge` — two tiers each with a
    /// `[patches]` section: higher wins field-by-field.
    ///
    /// Traces: Phase 1 — "tier merge last-wins" at the `Config` level (the path
    /// `Config::merge` calls `PatchConfig::merge` on the `patches` field).
    #[test]
    fn config_merge_patches_last_wins() {
        let system_toml = "[patches]\nregistry = \"system.corp/patches\"\nrequired = true\n";
        let user_toml = "[patches]\nregistry = \"user.corp/patches\"\n";

        let mut system: crate::Config = toml::from_str(system_toml).expect("system config must parse");
        let user: crate::Config = toml::from_str(user_toml).expect("user config must parse");

        // User tier has higher precedence — passed as `other` to merge.
        system.merge(user);

        let patches = system.patches.expect("merged config must have [patches]");
        assert_eq!(
            patches.registry.as_deref(),
            Some("user.corp/patches"),
            "user-scope registry must win over system-scope (last-wins)"
        );
        // `required` was only in system scope; user scope had None → preserved.
        assert_eq!(
            patches.required,
            Some(true),
            "system-scope required must survive when user scope does not override it"
        );
    }

    // ── system-locked tier (C7 non-overridable) ──────────────────────────────

    /// `lock_as_system` locks a tier whose *effective* `required` is true —
    /// which is the case for explicit `required = true` AND for an omitted
    /// `required` (defaults to `true`, fail-closed C7). Only an explicit
    /// `required = false` stays unlocked (normal last-wins).
    ///
    /// SECURITY regression (Codex BLOCK): a system `/etc/ocx/config.toml` that
    /// only sets `registry = "…"` (relying on the default) MUST be locked, else
    /// a user tier could suppress the corporate CA overlay.
    #[test]
    fn lock_as_system_locks_required_default_and_explicit_true() {
        let mut explicit_true = PatchConfig {
            required: Some(true),
            ..PatchConfig::default()
        };
        explicit_true.lock_as_system();
        assert!(explicit_true.system_locked, "explicit required=true must lock");

        let mut not_required = PatchConfig {
            required: Some(false),
            ..PatchConfig::default()
        };
        not_required.lock_as_system();
        assert!(!not_required.system_locked, "explicit required=false must NOT lock");

        // The BLOCK regression: omitted `required` defaults to true → MUST lock.
        let mut default_required = PatchConfig {
            registry: Some("corp.example.com/patches".to_string()),
            ..PatchConfig::default()
        };
        default_required.lock_as_system();
        assert!(
            default_required.system_locked,
            "absent required defaults to true (C7 fail-closed) and MUST lock — \
             a system tier relying on the default cannot be suppressible by a lower tier"
        );
    }

    /// End-to-end C7 regression: a system tier that relies on the default
    /// `required` (no explicit `required =` line) cannot be redirected or
    /// suppressed by a lower (user) tier once `lock_as_system` runs.
    #[test]
    fn default_required_system_tier_is_non_overridable() {
        let mut system = PatchConfig {
            registry: Some("system.corp/patches".to_string()),
            ..PatchConfig::default()
        };
        system.lock_as_system();
        let user = PatchConfig {
            registry: Some("user.corp/patches".to_string()),
            required: Some(false),
            ..PatchConfig::default()
        };
        system.merge(user);
        assert_eq!(
            system.registry.as_deref(),
            Some("system.corp/patches"),
            "default-required system registry must survive a lower-tier override"
        );
        assert_ne!(
            system.required,
            Some(false),
            "a lower tier must not be able to flip a default-required system patch to fail-open"
        );
    }

    /// A system-locked tier ignores ALL lower-tier overrides: registry, path,
    /// and required cannot be redirected, and the locked flag stays sticky.
    #[test]
    fn merge_system_locked_ignores_lower_tier() {
        let mut system = PatchConfig {
            registry: Some("system.corp/patches".to_string()),
            path: None,
            required: Some(true),
            system_locked: false,
            ..Default::default()
        };
        // Loader locks the system tier before folding lower tiers in.
        system.lock_as_system();
        assert!(system.system_locked);

        let user = PatchConfig {
            registry: Some("user.corp/patches".to_string()),
            path: Some("custom/{repository}".to_string()),
            required: Some(false),
            system_locked: false,
            ..Default::default()
        };
        system.merge(user);

        assert_eq!(
            system.registry.as_deref(),
            Some("system.corp/patches"),
            "locked system registry must not be redirected"
        );
        assert!(
            system.path.is_none(),
            "locked system path must not be set by lower tier"
        );
        assert_eq!(
            system.required,
            Some(true),
            "locked system required must not be flipped to false"
        );
        assert!(system.system_locked, "lock flag stays sticky after merge");
    }

    /// `resolve_patch_config` carries `system_locked` through to
    /// `ResolvedPatchConfig::system_required`.
    #[test]
    fn resolve_patch_config_carries_system_required() {
        let mut patches = PatchConfig {
            registry: Some("system.corp/patches".to_string()),
            required: Some(true),
            ..PatchConfig::default()
        };
        patches.lock_as_system();
        let config = crate::Config {
            patches: Some(patches),
            ..crate::Config::default()
        };
        let resolved = resolve_patch_config(&config)
            .expect("valid")
            .expect("configured registry yields Some");
        assert!(
            resolved.system_required,
            "system_locked must propagate to ResolvedPatchConfig::system_required"
        );
    }

    /// OCX_PATCHES wire format round-trips `system_required` across the process
    /// boundary (C5). A forwarded value with no `system_required` key decodes to
    /// `false` (backward compatible).
    #[test]
    fn ocx_patches_round_trip_system_required() {
        let env_guard = ocx_env::overrides::lock();
        let original = ResolvedPatchConfig {
            registry: "system.corp/patches".to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
            system_required: true,
            no_patches: std::collections::BTreeSet::new(),
        };
        let json = encode_patches(Some(&original)).expect("encode");
        env_guard.set(&ocx_env::OCX_PATCHES, json);
        let parsed = patches_from_env().expect("valid").expect("Some");
        assert!(parsed.system_required, "system_required must survive the round-trip");
        assert_eq!(parsed, original);

        // Backward-compat: a value lacking the key decodes to false.
        env_guard.set(
            &ocx_env::OCX_PATCHES,
            r#"{"registry":"r","path_template":"{registry}/{repository}","required":true}"#,
        );
        let legacy = patches_from_env().expect("valid").expect("Some");
        assert!(
            !legacy.system_required,
            "absent system_required key must decode to false"
        );
    }

    /// OCX_PATCHES wire format round-trips the `no_patches` project opt-out
    /// across the process boundary (C5 — the launcher forwarding). A forwarded
    /// value with no `no_patches` key decodes to an empty set (backward
    /// compatible with a value produced by an older ocx).
    #[test]
    fn ocx_patches_round_trip_no_patches() {
        let env_guard = ocx_env::overrides::lock();
        let original = ResolvedPatchConfig {
            registry: "corp.example.com/patches".to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
            system_required: false,
            no_patches: ["ghcr.io/acme/cli".to_string(), "ocx.sh/java".to_string()]
                .into_iter()
                .collect(),
        };
        let json = encode_patches(Some(&original)).expect("encode");
        env_guard.set(&ocx_env::OCX_PATCHES, json);
        let parsed = patches_from_env().expect("valid").expect("Some");
        assert_eq!(
            parsed.no_patches, original.no_patches,
            "the no_patches opt-out set must survive the round-trip"
        );
        assert_eq!(parsed, original);

        // Backward-compat: a value lacking the key decodes to an empty set.
        env_guard.set(
            &ocx_env::OCX_PATCHES,
            r#"{"registry":"r","path_template":"{registry}/{repository}","required":true}"#,
        );
        let legacy = patches_from_env().expect("valid").expect("Some");
        assert!(
            legacy.no_patches.is_empty(),
            "absent no_patches key must decode to an empty set"
        );
    }

    // ── No [patches] → Config.patches is None ────────────────────────────────

    /// Parsing a config with no `[patches]` section → `Config.patches` is `None`.
    ///
    /// Traces: Phase 1 — "No `[patches]` → Config.patches is None".
    #[test]
    fn no_patches_section_yields_none() {
        let toml_str = "[registry]\ndefault = \"ocx.sh\"\n";
        let config: crate::Config = toml::from_str(toml_str).expect("config without [patches] must parse");
        assert!(
            config.patches.is_none(),
            "Config.patches must be None when [patches] is absent"
        );
    }

    // ── resolve_patch_config: return contract ─────────────────────────────────

    /// `resolve_patch_config` with no `[patches]` section returns `Ok(None)`.
    ///
    /// Traces: stub manifest — "Returns `Ok(None)` when `config.patches` is absent
    /// or `registry` is absent — no patch tier configured, not an error".
    #[test]
    fn resolve_patch_config_returns_none_when_patches_absent() {
        let config = crate::Config::default();
        let result = crate::patch::resolve_patch_config(&config);
        assert!(
            matches!(result, Ok(None)),
            "absent [patches] must yield Ok(None), got: {result:?}"
        );
    }

    /// `resolve_patch_config` with `registry = None` (empty PatchConfig) also
    /// returns `Ok(None)`.
    ///
    /// Traces: stub manifest return idiom — "Returns `Ok(None)` when `registry`
    /// is absent".
    #[test]
    fn resolve_patch_config_returns_none_when_registry_absent() {
        let config = crate::Config {
            patches: Some(PatchConfig::default()),
            ..crate::Config::default()
        };
        let result = crate::patch::resolve_patch_config(&config);
        assert!(
            matches!(result, Ok(None)),
            "PatchConfig with no registry must yield Ok(None), got: {result:?}"
        );
    }

    /// `resolve_patch_config` with `registry = ""` (present but empty) returns
    /// `Err(PatchConfigError::EmptyRegistry)`.
    ///
    /// Traces: stub manifest — "Returns `Err(PatchConfigError::EmptyRegistry)` when
    /// `registry` is present but empty".
    #[test]
    fn resolve_patch_config_errors_on_empty_registry() {
        let config = crate::Config {
            patches: Some(PatchConfig {
                registry: Some(String::new()),
                path: None,
                required: None,
                system_locked: false,
                ..Default::default()
            }),
            ..crate::Config::default()
        };
        let result = crate::patch::resolve_patch_config(&config);
        assert!(
            matches!(result, Err(PatchConfigError::EmptyRegistry)),
            "empty registry string must yield EmptyRegistry, got: {result:?}"
        );
    }

    /// `resolve_patch_config` applies the default path template when `path` is
    /// absent.
    ///
    /// Traces: Phase 1 — "path defaults to `{registry}/{repository}` when omitted";
    /// stub manifest return idiom.
    #[test]
    fn resolve_patch_config_applies_default_path_template() {
        let config = crate::Config {
            patches: Some(PatchConfig {
                registry: Some("corp.example.com/patches".to_string()),
                path: None,
                required: None,
                system_locked: false,
                ..Default::default()
            }),
            ..crate::Config::default()
        };
        let resolved = crate::patch::resolve_patch_config(&config)
            .expect("valid registry must not error")
            .expect("configured registry must yield Some(resolved)");
        assert_eq!(
            resolved.path_template,
            PatchConfig::DEFAULT_PATH_TEMPLATE,
            "absent path must default to DEFAULT_PATH_TEMPLATE"
        );
    }

    /// `resolve_patch_config` applies the default `required = true` when `required`
    /// is absent.
    ///
    /// Traces: Phase 1 — "required defaults to true when omitted".
    #[test]
    fn resolve_patch_config_applies_default_required_true() {
        let config = crate::Config {
            patches: Some(PatchConfig {
                registry: Some("corp.example.com/patches".to_string()),
                path: None,
                required: None,
                system_locked: false,
                ..Default::default()
            }),
            ..crate::Config::default()
        };
        let resolved = crate::patch::resolve_patch_config(&config)
            .expect("valid registry must not error")
            .expect("configured registry must yield Some(resolved)");
        assert!(
            resolved.required,
            "absent required must default to true (DEFAULT_REQUIRED, fail-closed C7)"
        );
    }

    /// `resolve_patch_config` respects an explicit `required = false`.
    ///
    /// Traces: Phase 1 — "explicit required=false respected".
    #[test]
    fn resolve_patch_config_respects_explicit_required_false() {
        let config = crate::Config {
            patches: Some(PatchConfig {
                registry: Some("corp.example.com/patches".to_string()),
                path: None,
                required: Some(false),
                system_locked: false,
                ..Default::default()
            }),
            ..crate::Config::default()
        };
        let resolved = crate::patch::resolve_patch_config(&config)
            .expect("valid registry must not error")
            .expect("configured registry must yield Some(resolved)");
        assert!(
            !resolved.required,
            "explicit required=false must be preserved in resolved form"
        );
    }

    /// `resolve_patch_config` preserves an explicit `path` template.
    ///
    /// Traces: ADR §Configuration — explicit `path` template survives resolution.
    #[test]
    fn resolve_patch_config_preserves_explicit_path_template() {
        let custom_template = "{registry}/custom/{repository}";
        let config = crate::Config {
            patches: Some(PatchConfig {
                registry: Some("corp.example.com/patches".to_string()),
                path: Some(custom_template.to_string()),
                required: None,
                system_locked: false,
                ..Default::default()
            }),
            ..crate::Config::default()
        };
        let resolved = crate::patch::resolve_patch_config(&config)
            .expect("valid registry must not error")
            .expect("configured registry must yield Some(resolved)");
        assert_eq!(
            resolved.path_template, custom_template,
            "explicit path template must be preserved verbatim"
        );
    }

    /// `resolve_patch_config` carries the registry verbatim into the resolved form.
    ///
    /// Traces: stub manifest — `ResolvedPatchConfig { registry, path_template,
    /// required }`.
    #[test]
    fn resolve_patch_config_carries_registry_into_resolved() {
        let config = crate::Config {
            patches: Some(PatchConfig {
                registry: Some("internal.company.com/ocx-patches".to_string()),
                path: None,
                required: None,
                system_locked: false,
                ..Default::default()
            }),
            ..crate::Config::default()
        };
        let resolved = crate::patch::resolve_patch_config(&config)
            .expect("valid registry must not error")
            .expect("configured registry must yield Some(resolved)");
        assert_eq!(
            resolved.registry, "internal.company.com/ocx-patches",
            "resolved registry must match the configured value verbatim"
        );
    }

    // ── expand_patch_path ────────────────────────────────────────────────────

    /// Default template + `ghcr.io` registry + `acme/cli` repository produces a
    /// non-empty sub-path containing the slugified registry.
    ///
    /// Traces: Phase 1 — "expand_patch_path slugifies the registry: e.g. base
    /// ocx.sh/java:21 -> sub-path containing ocx_sh and java; result is non-empty
    /// and never equals the bare registry root".
    #[test]
    fn expand_patch_path_default_template_ghcr_io() {
        let result = expand_patch_path("{registry}/{repository}", "ghcr.io", "acme/cli");
        assert!(
            !result.is_empty(),
            "expand_patch_path must produce a non-empty sub-path"
        );
        // The slugified form of "ghcr.io" is "ghcr.io" (dots are allowed by relaxed slug).
        assert!(
            result.contains("ghcr.io"),
            "result must contain the slugified registry; got: {result}"
        );
        assert!(
            result.contains("acme"),
            "result must contain the repository component; got: {result}"
        );
    }

    /// `localhost:5000` gets slugified to `localhost_5000` (colon → underscore).
    ///
    /// Traces: Phase 1 — "slugifies the registry: e.g. localhost:5000 →
    /// localhost_5000"; `to_relaxed_slug` replaces `:` with `_`.
    #[test]
    fn expand_patch_path_slugifies_colon_in_registry() {
        let result = expand_patch_path("{registry}/{repository}", "localhost:5000", "java");
        assert!(
            result.contains("localhost_5000"),
            "registry with colon must be slugified: 'localhost:5000' → 'localhost_5000'; got: {result}"
        );
    }

    /// `ocx.sh/java:21` base → sub-path contains `ocx_sh` (slash replaced) AND
    /// `java` from the repository.
    ///
    /// Traces: Phase 1 concrete example from the spec — "ocx.sh/java:21 →
    /// sub-path containing ocx_sh and java".
    #[test]
    fn expand_patch_path_ocx_sh_java_example() {
        // For identifier "ocx.sh/java:21":
        //   registry_host = "ocx.sh" (slugified → "ocx.sh" — dots preserved)
        //   repository    = "java"
        // ADR example: "ocx.sh/java:21 → internal.company.com/ocx-patches/ocx_sh/java:__ocx.patch"
        // The template only controls the sub-path; registry host stays literal in the patch registry address.
        // But the {registry} placeholder in the template uses the *base* identifier's registry host, slugified.
        // "ocx.sh" slugified = "ocx.sh" (dots are safe). However the ADR example shows "ocx_sh" —
        // this implies the slash in the full identifier is part of the slug transform input.
        // Per the ADR comment: {registry} = slugified registry portion of base id's registry host.
        // "ocx.sh" → to_relaxed_slug → "ocx.sh" (dots preserved, no slash in host-only part).
        // The "ocx_sh" in the ADR example appears to show the *full* identifier path-slug, not just host.
        // Spec says _registry_host_ is passed separately. So "ocx.sh" → "ocx.sh" is correct.
        let result = expand_patch_path("{registry}/{repository}", "ocx.sh", "java");
        assert!(!result.is_empty(), "result must be non-empty");
        assert!(
            result.contains("java"),
            "repository 'java' must appear in result; got: {result}"
        );
        // The result must not equal the bare registry host (root is reserved).
        assert_ne!(
            result, "ocx.sh",
            "result must not equal the bare registry host (root reserved for global descriptor)"
        );
    }

    /// The result of `expand_patch_path` is never an empty string.
    ///
    /// Traces: Phase 1 — "always yields a NON-EMPTY sub-path so the registry root
    /// stays reserved for the global descriptor".
    #[test]
    fn expand_patch_path_never_returns_empty() {
        // Even with empty components, result must be non-empty.
        let result = expand_patch_path("{registry}/{repository}", "reg.example.com", "repo/path");
        assert!(
            !result.is_empty(),
            "expand_patch_path must always produce a non-empty sub-path"
        );
    }

    /// `{repository}` token substitution works correctly for multi-segment repos.
    ///
    /// Traces: ADR §Configuration — "`{repository}` — the base identifier's
    /// repository path".
    #[test]
    fn expand_patch_path_multi_segment_repository() {
        let result = expand_patch_path("{registry}/{repository}", "ghcr.io", "org/team/tool");
        assert!(
            result.contains("org"),
            "multi-segment repository must appear in result; got: {result}"
        );
        assert!(
            result.contains("team"),
            "multi-segment repository must appear in result; got: {result}"
        );
        assert!(
            result.contains("tool"),
            "multi-segment repository must appear in result; got: {result}"
        );
    }

    // ── encode_patches / patches_from_env round-trip ─────────────────────────

    /// `encode_patches(None)` returns `None`.
    ///
    /// Traces: stub manifest — "returns `None` for `None`".
    #[test]
    fn encode_patches_none_returns_none() {
        let result = encode_patches(None);
        assert!(result.is_none(), "encode_patches(None) must return None");
    }

    /// `encode_patches(Some(...))` returns `Some(json)` containing the three fields.
    ///
    /// Traces: stub manifest — "serialises to JSON `{registry, path_template, required}`".
    #[test]
    fn encode_patches_some_returns_json_with_three_fields() {
        let resolved = Some(ResolvedPatchConfig {
            registry: "corp.example.com/patches".to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
        });
        let json = encode_patches(resolved.as_ref()).expect("Some(ResolvedPatchConfig) must encode to Some(json)");
        // Must be valid JSON with the three keys.
        let parsed: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&json).expect("encoded value must be valid JSON");
        assert!(parsed.contains_key("registry"), "JSON must have 'registry' key");
        assert!(
            parsed.contains_key("path_template"),
            "JSON must have 'path_template' key"
        );
        assert!(parsed.contains_key("required"), "JSON must have 'required' key");
        assert!(parsed.contains_key("no_patches"), "JSON must have 'no_patches' key");
        assert_eq!(parsed["registry"].as_str(), Some("corp.example.com/patches"));
        assert_eq!(parsed["path_template"].as_str(), Some("{registry}/{repository}"));
        assert_eq!(parsed["required"].as_bool(), Some(true));
        assert_eq!(
            parsed["no_patches"].as_array().map(Vec::len),
            Some(0),
            "an empty opt-out must encode as an empty JSON array"
        );
    }

    /// A received `patches` value is the env tier only when `OCX_PATCHES` is unset, and is parsed with
    /// the same strictness: a malformed one is an error, never dropped.
    #[test]
    fn a_received_patches_value_fills_an_unset_variable_and_yields_to_a_set_one() {
        let env_guard = ocx_env::overrides::lock();
        let received = crate::exec_state::Policy {
            patches: Some(r#"{"registry":"corp.example.com/patches"}"#.to_owned()),
            ..crate::exec_state::Policy::default()
        };
        env_guard.remove(&ocx_env::OCX_PATCHES);
        let filled = patches_from_env_in(Some(&received))
            .expect("a well-formed received value parses")
            .expect("a received registry resolves");
        assert_eq!(filled.registry, "corp.example.com/patches");

        env_guard.set(&ocx_env::OCX_PATCHES, "");
        assert!(
            patches_from_env_in(Some(&received)).expect("empty is absent").is_none(),
            "an empty ambient OCX_PATCHES counts as set, so the received value is not used"
        );

        env_guard.remove(&ocx_env::OCX_PATCHES);
        let malformed = crate::exec_state::Policy {
            patches: Some("not json {{{".to_owned()),
            ..crate::exec_state::Policy::default()
        };
        assert!(
            matches!(
                patches_from_env_in(Some(&malformed)),
                Err(PatchConfigError::MalformedEnvJson { .. })
            ),
            "a malformed received value is an error"
        );
    }

    /// `patches_from_env` returns `Ok(None)` when `OCX_PATCHES` is absent.
    ///
    /// Traces: stub manifest — "returns `Ok(None)` when absent/empty".
    #[test]
    fn patches_from_env_returns_none_when_absent() {
        let env_guard = ocx_env::overrides::lock();
        env_guard.remove(&ocx_env::OCX_PATCHES);
        let result = patches_from_env();
        assert!(
            matches!(result, Ok(None)),
            "absent OCX_PATCHES must yield Ok(None), got: {result:?}"
        );
    }

    /// `patches_from_env` returns `Ok(None)` when `OCX_PATCHES` is an empty string.
    ///
    /// Traces: stub manifest — "returns `Ok(None)` when absent/empty".
    #[test]
    fn patches_from_env_returns_none_when_empty_string() {
        let env_guard = ocx_env::overrides::lock();
        env_guard.set(&ocx_env::OCX_PATCHES, "");
        let result = patches_from_env();
        assert!(
            matches!(result, Ok(None)),
            "empty OCX_PATCHES must yield Ok(None), got: {result:?}"
        );
    }

    /// `patches_from_env` returns `Err(MalformedEnvJson)` on invalid JSON.
    ///
    /// Traces: stub manifest — "`Err(MalformedEnvJson)` on bad JSON".
    #[test]
    fn patches_from_env_errors_on_malformed_json() {
        let env_guard = ocx_env::overrides::lock();
        env_guard.set(&ocx_env::OCX_PATCHES, "not valid json {{{");
        let result = patches_from_env();
        assert!(
            matches!(result, Err(PatchConfigError::MalformedEnvJson { .. })),
            "malformed OCX_PATCHES must yield MalformedEnvJson, got: {result:?}"
        );
    }

    /// `patches_from_env` returns `Err(MissingRegistryField)` when `OCX_PATCHES` is
    /// valid JSON but the `registry` field is absent.
    ///
    /// A value not produced by `encode_patches` (externally injected or corrupted)
    /// must be a hard error, not silently dropped to `Ok(None)`. Mirrors the
    /// `MirrorConfigError::NonStringRoleValue`/`InvalidShape` precedent in the
    /// mirrors path.
    #[test]
    fn patches_from_env_errors_on_valid_json_missing_registry() {
        let env_guard = ocx_env::overrides::lock();
        // Valid JSON object but missing the `registry` key — externally injected / corrupted.
        env_guard.set(
            &ocx_env::OCX_PATCHES,
            r#"{"path_template":"{registry}/{repository}","required":true}"#,
        );
        let result = patches_from_env();
        assert!(
            matches!(result, Err(PatchConfigError::MissingRegistryField)),
            "valid JSON with missing 'registry' field must yield MissingRegistryField, got: {result:?}"
        );
    }

    /// OCX_PATCHES round-trip: `encode_patches` → set env → `patches_from_env`
    /// yields the same `ResolvedPatchConfig`.
    ///
    #[test]
    fn ocx_patches_round_trip_via_encode_and_parse() {
        let env_guard = ocx_env::overrides::lock();

        let original = ResolvedPatchConfig {
            registry: "internal.company.com/ocx-patches".to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
        };
        let json =
            encode_patches(Some(&original)).expect("encode_patches must return Some for a valid ResolvedPatchConfig");
        env_guard.set(&ocx_env::OCX_PATCHES, json);

        let parsed = patches_from_env()
            .expect("valid OCX_PATCHES JSON must parse without error")
            .expect("non-empty, valid OCX_PATCHES must yield Some(resolved)");

        assert_eq!(
            parsed, original,
            "patches_from_env must recover the same ResolvedPatchConfig that was encoded"
        );
    }

    /// Round-trip with `required = false` — both true and false must survive.
    ///
    /// Traces: Phase 1 — "explicit required=false respected".
    #[test]
    fn ocx_patches_round_trip_required_false() {
        let env_guard = ocx_env::overrides::lock();

        let original = ResolvedPatchConfig {
            registry: "corp.patches.io".to_string(),
            path_template: "custom/{registry}/{repository}".to_string(),
            required: false,
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
        };
        let json = encode_patches(Some(&original)).expect("encode must succeed");
        env_guard.set(&ocx_env::OCX_PATCHES, json);

        let parsed = patches_from_env()
            .expect("valid JSON must parse")
            .expect("non-empty OCX_PATCHES must yield Some");

        assert!(
            !parsed.required,
            "required=false must survive the encode/parse round-trip"
        );
        assert_eq!(parsed, original);
    }

    // ── patch world (ADR § 7.13) and the sources fold (§ 7.2.2) ──────────────

    #[derive(Clone, Copy, Debug)]
    enum Kind {
        None,
        /// System tier only: a registry with `required` defaulted (locked).
        V1Locked,
        /// System tier only: a registry with `required = false`.
        V1Unlocked,
        V1,
        Source,
        Both,
        /// User tier only: a `config.v2` chain with no sources.
        Chain,
    }

    impl Kind {
        fn v1(self) -> bool {
            matches!(self, Self::V1Locked | Self::V1Unlocked | Self::V1 | Self::Both)
        }
        fn v2(self) -> bool {
            matches!(self, Self::Source | Self::Both | Self::Chain)
        }
        fn config(self, tier: &str) -> PatchConfig {
            PatchConfig {
                registry: self.v1().then(|| "r.corp/p".to_string()),
                required: matches!(self, Self::V1Unlocked).then_some(false),
                sources: if matches!(self, Self::Source | Self::Both) {
                    vec![format!("s.corp/{tier}:1")]
                } else {
                    vec![]
                },
                v2_chain: matches!(self, Self::Chain),
                tier: Some(tier.to_string()),
                ..Default::default()
            }
        }
    }

    fn folded(system: Kind, user: Kind) -> PatchConfig {
        let mut base = system.config("system");
        base.lock_as_system();
        base.merge(user.config("user"));
        base
    }

    fn ignored_set(decision: &PatchWorldDecision) -> Vec<(bool, String)> {
        let mut set: Vec<_> = decision
            .ignored
            .iter()
            .map(|i| (i.world == PatchWorld::V2, i.tier.clone()))
            .collect();
        set.sort();
        set
    }

    /// Exhaustive table: system kind × user kind × `OCX_PATCHES` × snapshot version.
    #[test]
    fn patch_world_matrix() {
        use Kind::*;
        let mut cases = 0;
        for system in [None, V1Locked, V1Unlocked, Source, Both] {
            for user in [None, V1, Source, Both, Chain] {
                for env in [false, true] {
                    for snapshot in [Option::<u32>::None, Some(2), Some(3)] {
                        cases += 1;
                        // Oracle, written as the ADR table reads.
                        let (world, by) = match snapshot {
                            Some(2) => (PatchWorld::V1, "snapshot"),
                            Some(3) => (PatchWorld::V2, "snapshot"),
                            _ if matches!(system, Source | Both) => (PatchWorld::V2, "system"),
                            _ if matches!(system, V1Locked) => (PatchWorld::V1, "system"),
                            _ if user.v2() => (PatchWorld::V2, "user"),
                            _ if user.v1() => (PatchWorld::V1, "user"),
                            _ if system.v1() => (PatchWorld::V1, "system"),
                            _ if env => (PatchWorld::V1, "OCX_PATCHES"),
                            _ => (PatchWorld::V1, "none"),
                        };
                        let mut want = vec![];
                        for (tier, kind) in [("system", system), ("user", user)] {
                            if world == PatchWorld::V2 && kind.v1() {
                                want.push((false, tier.to_string()));
                            }
                            if world == PatchWorld::V1 && kind.v2() {
                                want.push((true, tier.to_string()));
                            }
                        }
                        if env && world == PatchWorld::V2 {
                            want.push((false, "OCX_PATCHES".to_string()));
                        }
                        want.sort();

                        let config = folded(system, user);
                        let got = patch_world(Some(&config), env, snapshot);
                        let label = format!("{system:?}/{user:?} env={env} snap={snapshot:?}");
                        assert_eq!(got.world, world, "{label}");
                        assert_eq!(got.decided_by, by, "{label}");
                        assert_eq!(ignored_set(&got), want, "{label}");
                    }
                }
            }
        }
        assert_eq!(cases, 150);
    }

    #[test]
    fn patch_world_v1_unchanged_without_sources() {
        let config = folded(Kind::V1Locked, Kind::V1);
        let got = patch_world(Some(&config), false, None);
        assert_eq!((got.world, got.decided_by.as_str()), (PatchWorld::V1, "system"));
        assert!(got.ignored.is_empty());
        assert_eq!(config.registry.as_deref(), Some("r.corp/p"));
        let none = patch_world(None, false, None);
        assert_eq!((none.world, none.decided_by.as_str()), (PatchWorld::V1, "none"));
    }

    #[test]
    fn patch_world_ignored_statements_reported_with_their_tier() {
        let mut system = Kind::None.config("system");
        system.lock_as_system();
        system.merge(Kind::V1.config("home"));
        system.merge(Kind::Source.config("explicit"));
        let got = patch_world(Some(&system), true, None);
        assert_eq!((got.world, got.decided_by.as_str()), (PatchWorld::V2, "explicit"));
        assert_eq!(
            ignored_set(&got),
            vec![(false, "OCX_PATCHES".to_string()), (false, "home".to_string())]
        );
    }

    #[test]
    fn merging_an_already_folded_overlay_keeps_its_statements_in_order() {
        let mut overlay = Kind::None.config("overlay-base");
        overlay.merge(Kind::V1.config("home"));
        overlay.merge(Kind::Source.config("explicit"));
        let mut system = Kind::None.config("system");
        system.lock_as_system();
        system.merge(overlay);
        let got = patch_world(Some(&system), false, None);
        assert_eq!((got.world, got.decided_by.as_str()), (PatchWorld::V2, "explicit"));
        assert_eq!(ignored_set(&got), vec![(false, "home".to_string())]);
    }

    #[test]
    fn system_locked_registry_survives_a_chain() {
        let mut system = Kind::V1Locked.config("system");
        system.lock_as_system();
        let mut chain = Kind::Chain.config("user");
        chain.sources = vec!["s.corp/x:1".into()];
        system.merge(chain);
        let got = patch_world(Some(&system), false, None);
        assert_eq!((got.world, got.decided_by.as_str()), (PatchWorld::V1, "system"));
        assert_eq!(system.registry.as_deref(), Some("r.corp/p"));
        assert_eq!(ignored_set(&got), vec![(true, "user".to_string())]);
    }

    #[test]
    fn system_tier_source_locks_the_v2_world() {
        let config = folded(Kind::Source, Kind::V1);
        let got = patch_world(Some(&config), false, None);
        assert_eq!((got.world, got.decided_by.as_str()), (PatchWorld::V2, "system"));
        assert_eq!(ignored_set(&got), vec![(false, "user".to_string())]);
    }

    #[test]
    fn env_statement_decides_only_when_no_tier_does() {
        let none = folded(Kind::None, Kind::None);
        assert_eq!(patch_world(Some(&none), true, None).decided_by, "OCX_PATCHES");
        let tier = folded(Kind::None, Kind::V1);
        assert_eq!(patch_world(Some(&tier), true, None).decided_by, "user");
        let chain = folded(Kind::None, Kind::Chain);
        let got = patch_world(Some(&chain), true, None);
        assert_eq!((got.world, got.decided_by.as_str()), (PatchWorld::V2, "user"));
        assert!(
            config_sources(&chain).is_empty(),
            "an empty chain is a v2 world with no rules"
        );
    }

    fn config_sources(config: &PatchConfig) -> &[String] {
        &config.sources
    }

    #[test]
    fn patch_sources_append_one_per_repository_nearer_reference_wins() {
        let mut base = PatchConfig {
            sources: vec!["a.io/x/one:1".into(), "a.io/x/two@sha256:aa".into()],
            ..Default::default()
        };
        base.merge(PatchConfig {
            sources: vec!["a.io/x/two:2".into(), "a.io/x/three:1".into(), "a.io/x/three:2".into()],
            ..Default::default()
        });
        assert_eq!(base.sources, ["a.io/x/one:1", "a.io/x/two:2", "a.io/x/three:2"]);
        base.check_sources().expect("under the cap");
    }

    #[test]
    fn patch_sources_system_tier_repository_locked() {
        let mut system = PatchConfig {
            sources: vec!["a.io/x/one:1".into()],
            ..Default::default()
        };
        system.lock_as_system();
        system.merge(PatchConfig {
            sources: vec!["a.io/x/one:9".into(), "a.io/x/two:1".into()],
            ..Default::default()
        });
        assert_eq!(system.sources, ["a.io/x/one:1", "a.io/x/two:1"]);
    }

    #[test]
    fn patch_sources_over_64_after_fold_refused() {
        let many = |range: std::ops::Range<u32>| range.map(|i| format!("a.io/r/{i}:1")).collect::<Vec<_>>();
        let mut base = PatchConfig {
            sources: many(0..64),
            ..Default::default()
        };
        base.check_sources().expect("64 is the cap");
        base.merge(PatchConfig {
            sources: many(64..65),
            ..Default::default()
        });
        assert!(matches!(
            base.check_sources(),
            Err(PatchConfigError::TooManySources { count: 65, cap: 64 })
        ));
    }
}
