// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;
use std::str::FromStr;

use clap::Parser;
use ocx_config::chain_state::ChainState;
use ocx_package_manager::tasks::config_chain::{LegacyRefresh, RuleSourceSync, RuleSourceSyncReport, blocked_reason};
use ocx_package_manager::tasks::patch_sync::SyncRequest;
use ocx_setup::VersionSpec;

use crate::api::data::config_update::{
    ConfigUpdateStatus, LayerDrift, LegacyRefreshOut, LegacyRefreshStatus, SuccessorOut, SuccessorStatus,
    UpdateLayerOut,
};
use crate::api::data::patch_sync::RuleSetOut;

/// Refresh the managed-config snapshot from the registry.
///
/// Fetches the configured package, persists a new snapshot and reports what changed,
/// bypassing the background-refresh throttle. VERSION pins the sync (rollback = an
/// older version). `--pause` holds the background tick only, never the required gate,
/// for up to 7 days; with VERSION it pauses only after the sync succeeds, and any
/// update without it clears the pause. `--check` only reports, locally when offline;
/// it reports `check_unavailable` when the stored chain is unusable.
///
/// Exit codes: <https://ocx.sh/docs/reference/command-line/config/#config-update>
#[derive(Parser)]
pub struct ConfigUpdateArgs {
    /// Version to sync: tag, `sha256:<hex>`, or `tag@sha256:<hex>`.
    ///
    /// Omit to follow the seed's own source. A tag syncs that exact version
    /// (rollback included). A digest syncs the exact content. A `tag@digest`
    /// form verifies the tag resolves to the given digest before persisting.
    #[arg(
        value_name = "VERSION",
        value_parser = |s: &str| VersionSpec::from_str(s).map_err(|e| e.to_string()),
        conflicts_with_all = ["check", "resume"],
    )]
    version: Option<VersionSpec>,

    /// Report the managed-config tier's status without fetching or swapping.
    ///
    /// `status` is `already_current` when every layer was reached and matches, `checked` when a layer moved or
    /// is gone, and `check_unavailable` when a layer could not be reached or the stored chain is unusable.
    #[arg(long, conflicts_with_all = ["pause", "resume"])]
    check: bool,

    /// Pause the background refresh for a duration (e.g. `4h`, `3d`; max `7d`); an update without `--pause` clears it.
    ///
    /// Without a VERSION, freezes the on-disk state as-is (no fetch). With a
    /// VERSION, syncs the pin first and records the pause only on success.
    /// A pause is a temporary hold - for a permanent opt-out set
    /// `refresh = "manual"` in the `[managed]` seed.
    #[arg(long, value_name = "DURATION", value_parser = parse_pause_duration)]
    pause: Option<std::time::Duration>,

    /// Clear an active pause and refresh immediately.
    #[arg(long, conflicts_with = "pause")]
    resume: bool,
}

/// Clap value parser for `--pause`: the interval grammar, capped at `MAX_PAUSE_INTERVAL`.
fn parse_pause_duration(value: &str) -> Result<std::time::Duration, String> {
    let duration = ocx_config::refresh::parse_interval(value)
        .map_err(|error| ocx_config::managed::ManagedConfigError::InvalidInterval(error).to_string())?;
    if duration > ocx_config::managed_config::MAX_PAUSE_INTERVAL {
        return Err(format!(
            "pause duration '{value}' exceeds the maximum of 7d; use `refresh = \"manual\"` for a permanent hold"
        ));
    }
    Ok(duration)
}

impl ConfigUpdateArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        use ocx_config::managed::resolve_managed_target;
        use ocx_package_manager::ManagedConfigUpdateResult;
        use ocx_package_manager::tasks::config_chain::RefreshRequest;

        use crate::api::data::config_update::{ConfigUpdateChain, ConfigUpdateData, parse_timestamp, successor_notice};

        // No required-snapshot gate here: this command exists to satisfy exactly that missing state.
        let resolved = resolve_managed_target(context.config(), context.managed_config_env_override())?;

        let Some(resolved) = resolved else {
            context.api().report(&ConfigUpdateData {
                status: ConfigUpdateStatus::NotConfigured,
                source: None,
                digest: None,
                fetched_at: None,
                policy: None,
                kill_switches: Vec::new(),
                drift: None,
                tag: None,
                pause_ends_at: None,
                pinned: None,
                chain: Default::default(),
            })?;
            return Ok(ExitCode::SUCCESS);
        };

        if self.check {
            return execute_check(&context, &resolved).await;
        }

        let managed_paths = context.file_structure().state.managed_config();

        // `--pause` without VERSION writes the pause and fetches nothing, reported in offline
        // `--check`'s shape.
        if let Some(duration) = self.pause
            && self.version.is_none()
        {
            let pause = ocx_config::managed_config::ManagedConfigPause::for_duration(duration, None);
            ocx_config::managed_config::write_pause(&managed_paths, &pause).await?;
            let snapshot = context.managed_config_snapshot();
            context.api().report(&ConfigUpdateData {
                status: ConfigUpdateStatus::CheckUnavailable,
                source: Some(resolved.source.to_string()),
                digest: snapshot.map(|snapshot| snapshot.digest.clone()),
                fetched_at: snapshot.and_then(|snapshot| parse_timestamp(&snapshot.fetched_at)),
                policy: Some(resolved.refresh.to_string()),
                kill_switches: active_kill_switches(&context.env_slot().0.policy),
                drift: None,
                tag: snapshot.and_then(|snapshot| snapshot.tag.clone()),
                pause_ends_at: parse_timestamp(&pause.paused_until),
                pinned: None,
                chain: Default::default(),
            })?;
            return Ok(ExitCode::SUCCESS);
        }

        // The chain refresh runs first: on a host seeded with a legacy package it only evaluates the successor
        // offer and leaves today's fetch below to this command.
        let seed = resolved.source.to_string();
        let before = stored_chain(&context, &seed).await;
        let sync = RecordedRuleSourceSync::new(&context);
        // A failed sync of any kind (registry down, a chain this ocx refuses) restores the pause: it is cleared only by
        // a sync that worked.
        let held = if self.resume {
            ocx_config::managed_config::read_pause(&managed_paths).await
        } else {
            None
        };
        if held.is_some() {
            ocx_config::managed_config::clear_pause(&managed_paths).await?;
        }
        let refreshed = context
            .manager()
            .refresh_chain(
                RefreshRequest {
                    version: self.version.as_ref().map(ToString::to_string),
                    deadline: None,
                },
                &sync,
            )
            .await;
        let refreshed = match refreshed {
            Ok(refreshed) => refreshed,
            Err(error) => {
                if let Some(pause) = held {
                    ocx_config::managed_config::write_pause(&managed_paths, &pause).await?;
                }
                return Err(error.into());
            }
        };
        // The refresh logs its own warnings (rule sources, lower versions followed); printing them again would double them.
        let successor = refreshed.successor.as_ref();
        if let Some(notice) = successor.and_then(successor_notice) {
            eprintln!("{notice}");
        }
        let mut chain = ConfigUpdateChain {
            successor: successor.map(successor_out),
            rule_sets: sync.take_rows(),
            ..Default::default()
        };

        // Only after the sync succeeded: `--pause` with VERSION records the pause, any other update clears it.
        let pause_ends_at = if let Some(duration) = self.pause {
            let pause = ocx_config::managed_config::ManagedConfigPause::for_duration(
                duration,
                self.version.as_ref().map(|spec| spec.to_string()),
            );
            ocx_config::managed_config::write_pause(&managed_paths, &pause).await?;
            parse_timestamp(&pause.paused_until)
        } else {
            ocx_config::managed_config::clear_pause(&managed_paths).await?;
            None
        };
        let pinned = self.pause.and(self.version.as_ref()).map(|spec| spec.to_string());

        if !refreshed.legacy_seed {
            let after = stored_chain(&context, &seed).await;
            chain.config_layers = after
                .as_ref()
                .map(|after| update_layers(before.as_ref(), after))
                .unwrap_or_default();
            chain.legacy_refresh = legacy_refresh_out(&refreshed.legacy_refresh);
            chain.last_refreshed_at = after.as_ref().and_then(|after| parse_timestamp(&after.resolved_at));
            let root = after.as_ref().and_then(|after| after.config_layers.last());
            let changed = chain
                .config_layers
                .iter()
                .any(|layer| matches!(layer.drift, LayerDrift::Moved | LayerDrift::New));
            context.api().report(&ConfigUpdateData {
                status: if changed {
                    ConfigUpdateStatus::Updated
                } else {
                    ConfigUpdateStatus::AlreadyCurrent
                },
                source: Some(after.as_ref().map_or(seed, |after| after.root.clone())),
                digest: root.map(|layer| layer.manifest_digest.clone()),
                fetched_at: None,
                policy: Some(resolved.refresh.to_string()),
                kill_switches: active_kill_switches(&context.env_slot().0.policy),
                drift: None,
                tag: root.and_then(|layer| tag_of(&layer.reference)),
                pause_ends_at,
                pinned,
                chain,
            })?;
            return Ok(ExitCode::SUCCESS);
        }

        // `tag@digest` fetches the tag with the digest as a fail-closed assertion; fetching by digest
        // would never verify the tag.
        let (fetch_source, expected_digest) = match &self.version {
            None => (resolved.source.clone(), None),
            Some(VersionSpec::TagAndDigest { tag, digest }) => {
                (resolved.source.clone_with_tag(tag.as_str()), Some(digest.clone()))
            }
            Some(VersionSpec::Tag(tag)) => (resolved.source.clone_with_tag(tag.as_str()), None),
            Some(VersionSpec::Digest(digest)) => (resolved.source.clone_with_digest(digest.clone()), None),
        };
        let target = ocx_config::managed::ResolvedManagedConfig {
            source: fetch_source,
            ..resolved.clone()
        };

        let result = context
            .manager()
            .update_managed_config(&target, expected_digest.as_ref())
            .await?;

        let (status, digest) = match &result {
            ManagedConfigUpdateResult::AlreadyCurrent { digest } => {
                (ConfigUpdateStatus::AlreadyCurrent, Some(digest.clone()))
            }
            ManagedConfigUpdateResult::Updated { digest } => (ConfigUpdateStatus::Updated, Some(digest.clone())),
        };

        // A digest-pinned seed binds the required gate to that digest, so syncing another fails the
        // next command closed.
        if self.version.is_some()
            && let Some(seed_pin) = resolved.source.digest()
            && let ManagedConfigUpdateResult::Updated { digest } | ManagedConfigUpdateResult::AlreadyCurrent { digest } =
                &result
            && *digest != seed_pin
        {
            context.ui().warn(format!(
                "the [managed] seed pins digest {seed_pin} but this update synced {digest}; ordinary commands will \
                 fail the required gate until the seed pin is updated (re-run `ocx self setup --managed-config \
                 <ref>@<new-digest>`)"
            ));
        }

        context.api().report(&ConfigUpdateData {
            status,
            source: Some(target.source.to_string()),
            digest,
            fetched_at: None,
            policy: Some(resolved.refresh.to_string()),
            kill_switches: active_kill_switches(&context.env_slot().0.policy),
            drift: None,
            tag: target.source.tag().map(str::to_string),
            pause_ends_at,
            pinned,
            chain,
        })?;
        Ok(ExitCode::SUCCESS)
    }
}

/// `--check`: the local state plus live drift when the registry is reachable. Never persists,
/// swaps or modifies the pause; any probe failure degrades to the local state.
async fn execute_check(
    context: &crate::app::Context,
    resolved: &ocx_config::managed::ResolvedManagedConfig,
) -> anyhow::Result<ExitCode> {
    use crate::api::data::config_update::{ConfigUpdateChain, ConfigUpdateData, parse_timestamp};

    let snapshot = context.managed_config_snapshot();
    let source = resolved.source.to_string();
    let policy = resolved.refresh.to_string();
    let pause = ocx_config::managed_config::read_pause(&context.file_structure().state.managed_config()).await;

    // Offline, or a root that cannot be read, leaves the offer out; the rest of the report stands.
    let successor = match context.manager().check_chain().await {
        Ok(outcome) => outcome.successor.as_ref().map(successor_out),
        Err(error) => {
            log::debug!("config update --check: successor offer unavailable: {error}");
            None
        }
    };
    let mut chain = ConfigUpdateChain {
        successor,
        ..Default::default()
    };

    // A torn chain is not "no chain": the host runs without it, and the check must say so.
    let unusable = match read_stored_chain(context).await {
        Some(Err(unusable)) => Some(unusable.to_string()),
        // Absent or newer-format state on a required tier: the loader already named it.
        _ => context.loaded_config().chain_unusable.as_ref().map(ToString::to_string),
    };
    if let Some(reason) = &unusable {
        log::warn!("the stored configuration chain is unusable ({reason}); run 'ocx config update' to repair it");
    }
    chain.chain_unusable = unusable.clone();

    let (status, drift, digest, fetched_at, tag, source) = match stored_chain(context, &source).await {
        Some(state) => {
            chain.config_layers = check_layers(context, &state).await;
            chain.blocked = Some(chain.config_layers.iter().any(|layer| layer.blocked.is_some()));
            chain.last_refreshed_at = parse_timestamp(&state.resolved_at);
            let (status, drift) = derive_layers_status(&chain.config_layers);
            let root = state.config_layers.last();
            (
                status,
                drift,
                root.map(|layer| layer.manifest_digest.clone()),
                None,
                root.and_then(|layer| tag_of(&layer.reference)),
                state.root.clone(),
            )
        }
        None => {
            // `None` also covers a probe that never ran.
            let registry_digest = context.manager().probe_managed_config_digest(resolved).await;
            let (status, drift) = if unusable.is_some() {
                (ConfigUpdateStatus::CheckUnavailable, None)
            } else {
                derive_check_status(registry_digest.as_ref(), snapshot.map(|snapshot| &snapshot.digest))
            };
            (
                status,
                drift,
                snapshot.map(|snapshot| snapshot.digest.clone()),
                snapshot.and_then(|snapshot| parse_timestamp(&snapshot.fetched_at)),
                snapshot.and_then(|snapshot| snapshot.tag.clone()),
                source,
            )
        }
    };

    context.api().report(&ConfigUpdateData {
        status,
        source: Some(source),
        digest,
        fetched_at,
        policy: Some(policy),
        kill_switches: active_kill_switches(&context.env_slot().0.policy),
        drift,
        tag,
        pause_ends_at: pause.as_ref().and_then(|pause| parse_timestamp(&pause.paused_until)),
        pinned: pause.and_then(|pause| pause.pinned_version),
        chain,
    })?;
    Ok(ExitCode::SUCCESS)
}

/// The effective managed seed as the chain keys on it; `None` without a managed tier.
pub(crate) fn effective_seed(context: &crate::app::Context) -> anyhow::Result<Option<String>> {
    Ok(
        ocx_config::managed::resolve_managed_target(context.config(), context.managed_config_env_override())?
            .map(|resolved| resolved.source.to_string()),
    )
}

/// The stored chain pointer when it belongs to `seed`; a torn or foreign pointer reads as no chain.
pub(crate) async fn stored_chain(
    context: &crate::app::Context,
    seed: &str,
) -> Option<ocx_config::chain_state::ChainState> {
    read_stored_chain(context)
        .await?
        .ok()
        .flatten()
        .map(|stored| stored.state)
        .filter(|state| state.seed == seed)
}

/// The chain pointer as stored, keeping why it does not apply; `None` when the read task itself failed.
async fn read_stored_chain(
    context: &crate::app::Context,
) -> Option<Result<Option<ocx_config::chain_state::StoredChain>, ocx_config::chain_state::ChainUnusable>> {
    let paths = ocx_config::chain_state::ChainPaths::for_home(context.file_structure().root());
    tokio::task::spawn_blocking(move || ocx_config::chain_state::read_chain(&paths))
        .await
        .ok()
}

/// The platform whose companions a rule-source sync resolves, as today's descriptor sync does.
pub(crate) fn sync_platforms() -> Vec<ocx_oci::Platform> {
    vec![ocx_oci::Platform::current().unwrap_or_else(ocx_oci::Platform::any)]
}

fn tag_of(reference: &str) -> Option<String> {
    reference
        .split_once('@')
        .map_or(reference, |(name, _)| name)
        .rsplit_once(':')
        .filter(|(_, tag)| !tag.contains('/'))
        .map(|(_, tag)| tag.to_owned())
}

fn successor_out(offer: &ocx_package_manager::tasks::config_chain::SuccessorOffer) -> SuccessorOut {
    use ocx_package_manager::tasks::config_chain::SuccessorOffer;

    match offer {
        SuccessorOffer::Offered { source, reason } => SuccessorOut {
            status: SuccessorStatus::Offered,
            source: Some(source.clone()),
            reason: Some(reason.clone()),
        },
        SuccessorOffer::Blocked { source, layer, refusal } => SuccessorOut {
            status: SuccessorStatus::Blocked,
            source: Some(source.clone()),
            reason: Some(blocked_reason(layer, refusal)),
        },
        SuccessorOffer::Unreadable { reason } => SuccessorOut {
            status: SuccessorStatus::Unreadable,
            source: None,
            reason: Some(reason.clone()),
        },
        SuccessorOffer::None => SuccessorOut {
            status: SuccessorStatus::None,
            source: None,
            reason: None,
        },
    }
}

fn legacy_refresh_out(refresh: &LegacyRefresh) -> Option<LegacyRefreshOut> {
    match refresh {
        LegacyRefresh::NotApplicable => None,
        LegacyRefresh::Refreshed => Some(LegacyRefreshOut {
            status: LegacyRefreshStatus::Ok,
            reason: None,
        }),
        LegacyRefresh::Failed(reason) => Some(LegacyRefreshOut {
            status: LegacyRefreshStatus::Failed,
            reason: Some(reason.clone()),
        }),
    }
}

/// What a refresh did to each document, against the pointer it replaced.
fn update_layers(before: Option<&ChainState>, after: &ChainState) -> Vec<UpdateLayerOut> {
    after
        .config_layers
        .iter()
        .map(|layer| {
            let previous = before.and_then(|before| {
                before
                    .config_layers
                    .iter()
                    .find(|previous| previous.reference == layer.reference)
            });
            let drift = match previous {
                None => LayerDrift::New,
                Some(previous) if previous.manifest_digest != layer.manifest_digest => LayerDrift::Moved,
                Some(_) => LayerDrift::Unchanged,
            };
            UpdateLayerOut {
                reference: layer.reference.clone(),
                manifest_digest: layer.manifest_digest.clone(),
                version: layer.version.clone(),
                previous_version: previous
                    .filter(|_| drift == LayerDrift::Moved)
                    .and_then(|previous| previous.version.clone()),
                drift,
                blocked: None,
            }
        })
        .collect()
}

/// `--check`: each stored layer's manifest digest against the registry's; nothing is fetched beyond the manifest.
async fn check_layers(context: &crate::app::Context, state: &ChainState) -> Vec<UpdateLayerOut> {
    let client = context.manager().managed_config_client();
    let mut layers = Vec::with_capacity(state.config_layers.len());
    for layer in &state.config_layers {
        let probed = match (
            client,
            ocx_oci::OciIdentifier::parse_target(&layer.reference, ocx_oci::DEFAULT_REGISTRY),
        ) {
            (Some(client), Ok(identifier)) => {
                ocx_config::managed_config::probe_managed_config_digest(client, &identifier)
                    .await
                    .inspect_err(|error| log::debug!("layer probe for '{}' failed: {error}", layer.reference))
                    .ok()
            }
            _ => None,
        };
        let drift = match probed {
            Some(Some(digest)) if digest == layer.manifest_digest => LayerDrift::Unchanged,
            Some(Some(_)) => LayerDrift::Moved,
            Some(None) => LayerDrift::NotFound,
            None => LayerDrift::Unreachable,
        };
        // A moved document is read once more for its `requires`: a refresh would refuse it, and the report says so.
        let blocked = match (drift, client) {
            (LayerDrift::Moved, Some(client)) => moved_layer_block(client, &layer.reference).await,
            _ => None,
        };
        layers.push(UpdateLayerOut {
            reference: layer.reference.clone(),
            manifest_digest: layer.manifest_digest.clone(),
            version: layer.version.clone(),
            previous_version: None,
            drift,
            blocked,
        });
    }
    layers
}

/// Why this `ocx` could not apply the document `reference` now names, or any base it now extends, or `None` when it
/// can or nothing can be read. The walk is bounded: a moved leaf can name bases the stored chain never held.
async fn moved_layer_block(client: &ocx_oci::client::Client, reference: &str) -> Option<String> {
    use ocx_config::document::{DocumentOrigin, RequiresGate, read_header};
    use ocx_oci::client::{DocumentLimits, ReadAddressing};

    const MAX_WALK: usize = 32;
    let limits = DocumentLimits {
        max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
        max_document_bytes: ocx_config::document::MAX_DOCUMENT_BYTES as u64,
        max_annotations: DocumentLimits::MAX_ANNOTATIONS,
    };
    let gate = ocx_package::requires_gate::OcxRequiresGate::new(crate::app::version());
    let mut pending = vec![reference.to_owned()];
    let mut seen = std::collections::HashSet::new();
    while let Some(next) = pending.pop() {
        if seen.len() >= MAX_WALK || !seen.insert(next.clone()) {
            continue;
        }
        let Ok(identifier) = ocx_oci::OciIdentifier::parse_target(&next, ocx_oci::DEFAULT_REGISTRY) else {
            continue;
        };
        let Some(document) = client
            .fetch_document(
                &identifier,
                ocx_oci::media_type::DocumentKind::Config,
                ReadAddressing::Mirrored,
                &limits,
            )
            .await
            .inspect_err(|error| log::debug!("layer read for '{next}' failed: {error}"))
            .ok()
            .flatten()
        else {
            continue;
        };
        let Ok(header) = read_header(&document.document_bytes, DocumentOrigin::Chain) else {
            continue;
        };
        if let Some(refusal) = header.requires.and_then(|requires| gate.check(&requires).err()) {
            return Some(refusal.to_string());
        }
        pending.extend(header.extends);
    }
    None
}

/// `--check` status of a chain host: drift when any layer moved, current only when every layer was reached and matched.
fn derive_layers_status(layers: &[UpdateLayerOut]) -> (ConfigUpdateStatus, Option<bool>) {
    if layers
        .iter()
        .any(|layer| matches!(layer.drift, LayerDrift::Moved | LayerDrift::NotFound))
    {
        (ConfigUpdateStatus::Checked, Some(true))
    } else if layers.is_empty() || layers.iter().any(|layer| layer.drift == LayerDrift::Unreachable) {
        (ConfigUpdateStatus::CheckUnavailable, None)
    } else {
        (ConfigUpdateStatus::AlreadyCurrent, Some(false))
    }
}

/// The rule-source sync of a refresh, over the sources of the chain the refresh just committed (a source only the
/// new chain names is synced too), with the per-source rows kept for the report's `rule_sets[]`.
pub(crate) struct RecordedRuleSourceSync<'a> {
    context: &'a crate::app::Context,
    rows: std::sync::Mutex<Vec<RuleSetOut>>,
}

impl<'a> RecordedRuleSourceSync<'a> {
    pub(crate) fn new(context: &'a crate::app::Context) -> Self {
        Self {
            context,
            rows: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn take_rows(&self) -> Vec<RuleSetOut> {
        std::mem::take(&mut *self.rows.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// The manager whose rule world is the post-refresh configuration's; the current one when the reload fails.
    async fn manager_after_refresh(&self) -> ocx_package_manager::PackageManager {
        let manager = self.context.manager().clone();
        let loaded = match self.context.reload_config().await {
            Ok(loaded) => loaded,
            Err(error) => {
                log::debug!("config update: configuration reload failed, syncing the prior sources: {error}");
                return manager;
            }
        };
        let Some(before) = manager.patch_v2().cloned() else {
            return manager;
        };
        let env_statement = ocx_config::patch::patches_from_env().is_ok_and(|statement| statement.is_some());
        // Rebuilt from the reloaded chain, so the documents it just committed delegate policy to the rule sets
        // the same refresh admits; a copy of the pre-refresh world would carry none.
        let v2 = ocx_package_manager::tasks::patch_discovery::PatchV2::from_host(
            ocx_package_manager::tasks::patch_discovery::PatchV2Inputs {
                decision: ocx_config::patch::patch_world(loaded.merged.patches.as_ref(), env_statement, None),
                sources: loaded
                    .merged
                    .patches
                    .as_ref()
                    .map(|patches| patches.sources.clone())
                    .unwrap_or_default(),
                system_sources: before.system_sources.clone(),
                facts: before.facts.as_ref().clone(),
                trust: before.trust.clone(),
                host_local: &loaded.local_only,
                chain: loaded.chain.as_ref(),
                snapshot: before.snapshot.clone(),
                fallback: before.fallback.clone(),
                default_registry: self.context.default_registry(),
            },
        );
        let v2 = match v2 {
            Ok(v2) => v2,
            Err(error) => {
                log::debug!("config update: the refreshed chain does not re-read, syncing the prior sources: {error}");
                return manager;
            }
        };
        manager.with_patch_v2(Some(v2))
    }
}

impl RuleSourceSync for RecordedRuleSourceSync<'_> {
    fn sync<'a>(
        &'a self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = ocx_package_manager::Result<RuleSourceSyncReport>> + Send + 'a>,
    > {
        Box::pin(async move {
            let manager = self.manager_after_refresh().await;
            // Read before the sync overwrites the pin, to tell `pinned` from `unchanged`.
            let prior: Vec<_> = manager
                .patch_v2()
                .map(|v2| v2.sources.clone())
                .unwrap_or_default()
                .iter()
                .map(|source| super::patch_sync::read_source_pin(self.context, source))
                .collect();
            let outcome = manager
                .sync(&SyncRequest {
                    platforms: sync_platforms(),
                })
                .await?;
            let mut failed_sources = Vec::new();
            let mut rows = Vec::new();
            for (source, before) in outcome.sources.iter().zip(prior) {
                let row = super::patch_sync::rule_set_row(self.context, source, before.as_ref());
                if let Some(reason) = &row.reason {
                    failed_sources.push((row.source.clone(), reason.clone()));
                }
                rows.push(row);
            }
            *self.rows.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = rows;
            Ok(RuleSourceSyncReport { failed_sources })
        })
    }
}

/// `--check` status and drift flag. `already_current` only when the probe ran and matched the
/// snapshot; a probe that did not run is `CheckUnavailable`, never a false-healthy `already_current`.
fn derive_check_status(
    registry_digest: Option<&ocx_oci::Digest>,
    snapshot_digest: Option<&ocx_oci::Digest>,
) -> (crate::api::data::config_update::ConfigUpdateStatus, Option<bool>) {
    use crate::api::data::config_update::ConfigUpdateStatus;

    match registry_digest {
        Some(remote) => {
            let drifted = snapshot_digest != Some(remote);
            let status = if drifted {
                ConfigUpdateStatus::Checked
            } else {
                ConfigUpdateStatus::AlreadyCurrent
            };
            (status, Some(drifted))
        }
        None => (ConfigUpdateStatus::CheckUnavailable, None),
    }
}

/// The active kill switches relevant to the managed-config tier.
///
/// `slot` is the resolved env tier: an explicitly set variable, else what the parent ocx passed down.
fn active_kill_switches(slot: &ocx_config::exec_state::Policy) -> Vec<String> {
    use ocx_config::exec_state::received::relaxing_bool;

    let mut switches = Vec::new();
    for (var, received) in [
        (&ocx_env::OCX_NO_CONFIG_REFRESH, slot.no_config_refresh),
        (&ocx_env::OCX_NO_CONFIG, slot.no_config),
    ] {
        if relaxing_bool(var, received) {
            switches.push(var.name.to_owned());
        }
    }
    switches
}

#[cfg(test)]
mod tests {
    use ocx_oci::Digest;

    use ocx_config::chain_state::ChainState;

    use super::{active_kill_switches, derive_check_status, derive_layers_status, parse_pause_duration, update_layers};
    use crate::api::data::config_update::{ConfigUpdateStatus, LayerDrift, UpdateLayerOut};

    #[test]
    fn received_kill_switches_are_reported_until_the_variable_says_otherwise() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_NO_CONFIG_REFRESH);
        env.remove(&ocx_env::OCX_NO_CONFIG);
        let slot = ocx_config::exec_state::Policy {
            no_config_refresh: Some(true),
            no_config: Some(true),
            ..Default::default()
        };
        assert_eq!(
            active_kill_switches(&slot),
            vec!["OCX_NO_CONFIG_REFRESH".to_owned(), "OCX_NO_CONFIG".to_owned()]
        );
        env.set(&ocx_env::OCX_NO_CONFIG_REFRESH, "0");
        assert_eq!(active_kill_switches(&slot), vec!["OCX_NO_CONFIG".to_owned()]);
    }

    fn digest(seed: char) -> Digest {
        Digest::Sha256(seed.to_string().repeat(64))
    }

    /// Regression: a probe that did NOT run (`registry_digest ==
    /// None` — offline / no client / source absent / auth / registry error)
    /// must NEVER report `already_current`. It surfaces `check_unavailable` so
    /// operators can tell "verified current" from "couldn't check".
    #[test]
    fn probe_unavailable_is_never_already_current() {
        let (status, drift) = derive_check_status(None, Some(&digest('a')));
        assert_eq!(status, ConfigUpdateStatus::CheckUnavailable);
        assert_eq!(drift, None, "an unavailable probe reports no drift verdict");

        // Also holds when there is no local snapshot at all.
        let (status_no_snapshot, _) = derive_check_status(None, None);
        assert_eq!(status_no_snapshot, ConfigUpdateStatus::CheckUnavailable);
    }

    /// A probe that ran and matched the local snapshot digest is verified
    /// current — the only path to `already_current`.
    #[test]
    fn probe_matching_snapshot_is_already_current() {
        let (status, drift) = derive_check_status(Some(&digest('a')), Some(&digest('a')));
        assert_eq!(status, ConfigUpdateStatus::AlreadyCurrent);
        assert_eq!(drift, Some(false));
    }

    /// A probe that ran and differs from the local snapshot reports drift.
    #[test]
    fn probe_mismatched_snapshot_is_checked_with_drift() {
        let (status, drift) = derive_check_status(Some(&digest('b')), Some(&digest('a')));
        assert_eq!(status, ConfigUpdateStatus::Checked);
        assert_eq!(drift, Some(true));
    }

    /// A probe that ran with no local snapshot at all is drift (nothing to
    /// match), never a false `already_current`.
    #[test]
    fn probe_ran_without_local_snapshot_is_checked_with_drift() {
        let (status, drift) = derive_check_status(Some(&digest('b')), None);
        assert_eq!(status, ConfigUpdateStatus::Checked);
        assert_eq!(drift, Some(true));
    }

    // ── chain layers ────────────────────────────────────────────────────────

    fn layer(reference: &str, manifest: char, version: &str) -> ocx_config::chain_state::ChainLayerState {
        ocx_config::chain_state::ChainLayerState {
            reference: reference.into(),
            manifest_digest: digest(manifest),
            config_digest: digest('c'),
            version: Some(version.into()),
            verified_by: None,
            first_path: vec![reference.into()],
            pinned_by: None,
            pin_entry: None,
            replaced_digest: None,
            replaced_in: None,
            also_via: Vec::new(),
            pinned_path: false,
        }
    }

    fn state(layers: Vec<ocx_config::chain_state::ChainLayerState>) -> ChainState {
        ChainState {
            format: ChainState::FORMAT,
            written_by: "0.7.0".into(),
            resolved_at: "2026-12-04T10:00:00Z".into(),
            seed: "corp/leaf:1".into(),
            seed_digest: None,
            root: "corp/leaf:1".into(),
            root_version: None,
            moved: false,
            seed_config_digest: None,
            config_layers: layers,
        }
    }

    #[test]
    fn a_refresh_reports_each_layer_as_moved_new_or_unchanged() {
        let before = state(vec![
            layer("corp/base:1", 'a', "1.0.0"),
            layer("corp/leaf:1", 'b', "1.0.0"),
        ]);
        let after = state(vec![
            layer("corp/base:1", 'd', "1.1.0"),
            layer("corp/unit:1", 'e', "1.0.0"),
            layer("corp/leaf:1", 'b', "1.0.0"),
        ]);

        let layers = update_layers(Some(&before), &after);

        let drifts: Vec<_> = layers.iter().map(|layer| layer.drift).collect();
        assert_eq!(drifts, [LayerDrift::Moved, LayerDrift::New, LayerDrift::Unchanged]);
        assert_eq!(layers[0].previous_version.as_deref(), Some("1.0.0"));
        assert_eq!(layers[1].previous_version, None);
    }

    #[test]
    fn a_check_is_current_only_when_every_layer_was_reached_and_matched() {
        let row = |drift| UpdateLayerOut {
            reference: "corp/base:1".into(),
            manifest_digest: digest('a'),
            version: None,
            previous_version: None,
            drift,
            blocked: None,
        };
        let status = |drifts: &[LayerDrift]| derive_layers_status(&drifts.iter().map(|d| row(*d)).collect::<Vec<_>>());
        assert_eq!(
            status(&[LayerDrift::Unchanged]),
            (ConfigUpdateStatus::AlreadyCurrent, Some(false))
        );
        assert_eq!(
            status(&[LayerDrift::Unchanged, LayerDrift::Moved]),
            (ConfigUpdateStatus::Checked, Some(true))
        );
        assert_eq!(
            status(&[LayerDrift::Unchanged, LayerDrift::Unreachable]),
            (ConfigUpdateStatus::CheckUnavailable, None),
            "an unreached layer is never reported current"
        );
        assert_eq!(
            status(&[LayerDrift::Unchanged, LayerDrift::NotFound]),
            (ConfigUpdateStatus::Checked, Some(true)),
            "a document the registry no longer serves is drift, not an outage"
        );
    }

    // ── --pause value parser (shared interval grammar + 7d cap) ─────────────

    #[test]
    fn parse_pause_accepts_grammar_within_cap() {
        assert_eq!(
            parse_pause_duration("4h").unwrap(),
            std::time::Duration::from_secs(4 * 3600)
        );
        assert_eq!(
            parse_pause_duration("7d").unwrap(),
            ocx_config::managed_config::MAX_PAUSE_INTERVAL,
            "the cap itself is accepted (inclusive ceiling)"
        );
    }

    #[test]
    fn parse_pause_rejects_over_cap() {
        let err = parse_pause_duration("8d").expect_err("over-cap must be rejected");
        assert!(err.contains("maximum of 7d"), "error names the cap: {err}");
    }

    #[test]
    fn parse_pause_rejects_malformed() {
        parse_pause_duration("soon").expect_err("malformed duration must be rejected");
        parse_pause_duration("").expect_err("empty duration must be rejected");
    }
}
