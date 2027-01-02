// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use crate::app::use_version::Running;
use crate::app::use_version::choose::{Chosen, OcxFiles};
use ocx_package_manager::exec_env::ChildOcx;
use ocx_package_manager::tasks::use_version::IndexSources;
use std::path::{Path, PathBuf};

use ocx_config::exec_state::{
    Disagreement, ExecState, Inherited, Narrowing, PolicyInputs, PolicyLayer, RootFlags, UnreadableReason, WriteMode,
};
use ocx_config::loader::ConfigInputs;
use ocx_config::loader::ConfigLoader;
use ocx_config::tls::TlsError;
use ocx_config::tls::resolve_extra_roots;
use ocx_console::{ColorModeConfig, Printer, UserInterface};
use ocx_package::publisher::Publisher;
use ocx_package::requires_gate::OcxRequiresGate;
use ocx_package_manager::exec_env::ProjectionWarning;
use ocx_package_manager::record::RecordedConfig;
use ocx_store::file_structure::{self, StateStore};
use ocx_util::tls::ExtraRoots;

use crate::api;
use crate::command::package_sign_common::resolve_public_rekor;

use super::ContextOptions;
use super::index_check::{IndexCheckPosture, index_suppressed_by_local_mirror};

/// One invocation's resolved state, behind a box so that passing it by value moves one pointer.
///
/// A debug build keeps several copies of a by-value `Context` in every dispatcher arm and caller
/// frame, so an inline struct overflows a 2 MiB test thread. Keep its fields in `ContextState`.
#[derive(Clone)]
pub struct Context(Box<ContextState>);

impl std::ops::Deref for Context {
    type Target = ContextState;

    fn deref(&self) -> &ContextState {
        &self.0
    }
}

impl std::ops::DerefMut for Context {
    fn deref_mut(&mut self) -> &mut ContextState {
        &mut self.0
    }
}

#[derive(Clone)]
pub struct ContextState {
    blob_lookup: std::sync::Arc<ocx_oci::blob_lookup::BlobLookup>,
    cache_location: Option<ocx_oci::blob_lookup::CacheLocation>,
    retention: ocx_config::retention::RetentionConfig,
    offline: bool,
    project_path: Option<PathBuf>,
    remote_client: Option<ocx_oci::Client>,
    oci_index: Option<ocx_index::OciIndex>,
    /// One `index.ocx.sh`-protocol source per index-bearing namespace (`adr_index_indirection.md`),
    /// chained ahead of `oci_index`, as a command that sets no `--verify` / `--no-verify` flag sees them
    /// (the `OCX_NO_VERIFY` opt-out applied); empty under `--offline`.
    index_sources: Vec<ocx_index::OcxIndex>,
    /// The same sources with their signed-catalog check, whatever `OCX_NO_VERIFY` says.
    checked_index_sources: Vec<ocx_index::OcxIndex>,
    /// Namespaces whose enforced index a registry-role mirror pulled off: read refuses at the first read
    /// of each, for a command whose catalog check runs. Empty under `--offline`, which reads nothing remote.
    refused_namespaces: Vec<String>,
    /// The resolved catalog-check decision; kept so a source built later (`canonical_index_source`)
    /// is judged like the rest.
    index_check: IndexCheckPosture,
    /// Registry client built lazily by [`Self::verify_client`], present even under `--offline`,
    /// which blocks only the Sigstore trust services. Shared so every caller reuses one auth
    /// store, token cache and connection pool.
    registry_client_cell: std::sync::Arc<std::sync::OnceLock<ocx_oci::Client>>,
    mirror_map: ocx_oci::MirrorMap,
    local_index: ocx_index::LocalIndex,
    file_structure: file_structure::FileStructure,
    api: api::Api,
    ui: UserInterface,
    default_index: ocx_index::Index,
    manager: ocx_package_manager::PackageManager,
    default_registry: String,
    config_trust: ocx_trust::TrustConfig,
    config_sigstore: Option<ocx_trust::SigstoreInstances>,
    /// Whether `--global` selected `$OCX_HOME/ocx.toml`.
    global: bool,
    /// The resolution policy an execution record states about this invocation.
    recorded_config: RecordedConfig,
    /// The received `OCX_CONFIG` entries skipped because their files had vanished (`ocx shell state` only).
    skipped_received_config: Vec<PathBuf>,
    /// The `toolchain_dir` root, already past every refusal; `None` for the in-project default.
    toolchain_root: Option<ocx_config::ToolchainRoot>,
    concurrency: ocx_package_manager::Concurrency,
    progress: ocx_console::progress::ProgressManager,
    /// The fully merged config (every tier).
    config: ocx_config::Config,
    /// The tiers a managed payload folds between: `config_base` below it, `config_overlay`
    /// (`OCX_CONFIG` / `--config`) above it. Kept from the one load, since a second load would
    /// re-emit the loader's discovery warnings.
    config_base: ocx_config::Config,
    config_overlay: ocx_config::Config,
    /// The one load itself, for `ocx config why`, which reads each tier's raw table.
    loaded_config: ocx_config::loader::LoadedConfig,
    /// What the load read from outside the process's own tiers, to repeat it after a refresh committed a new chain.
    config_replay: ConfigReplay,
    /// The locally-authored `[mirrors]` table [`is_published_namespace`] needs after init; never
    /// the merged view, or a managed payload could revoke the verified index path.
    local_mirrors: Option<std::collections::HashMap<String, ocx_config::mirror::MirrorConfig>>,
    /// Resolved once so every consumer (the required gate, `config update`, the refresh hook)
    /// agrees on one value.
    managed_config_env_override: Option<String>,
    /// Hosts reachable over plain HTTP, resolved once so every plain-HTTP gate agrees on a host.
    insecure_hosts: Vec<String>,
    /// `Some` only when the snapshot identity-matches the effective source.
    managed_config_snapshot: Option<ocx_config::managed_config::ManagedConfigSnapshot>,
    /// Digest of the active patch snapshot's file bytes.
    patch_snapshot_digest: Option<ocx_oci::Digest>,
    /// The host-local view document verification reads; a chain-provided `[sigstore]`, key, CA or mirror never reaches it.
    trust_inputs: ocx_package_manager::tasks::document_trust::TrustInputs,
    /// Which patch mechanism this invocation composes with, decided once so every consumer agrees.
    patch_world: ocx_config::patch::PatchWorldDecision,
    /// The `[records]` config tier, already SYSTEM-clamped by the loader. Held raw because a
    /// resolved policy re-folded with the per-command flags would lose the clamp.
    records_config: ocx_package_manager::record::RecordsOptions,
    /// The `OCX_RECORDS_*` tier, read once so every frame of one invocation
    /// folds the same values.
    records_env: ocx_package_manager::record::RecordsOptions,
    /// Extra-CA roots across env and every `config.toml` tier, pre-applied to every registry,
    /// index and forge client.
    extra_roots_merged: ExtraRoots,
    /// Extra-CA roots from env and the local tiers only, so the managed-tier fetch is never
    /// secured by material that tier delivered.
    extra_roots_local: ExtraRoots,
    /// The view `try_init` handed the process-wide Sigstore install, kept so a test reads this
    /// context's own answer, not whichever install won the first-wins global.
    #[cfg(test)]
    extra_roots_sigstore: ExtraRoots,
    /// Resolved on first use, so only a command that runs an update check prints `[update]` warnings.
    update_policy: std::sync::OnceLock<ocx_config::update::ResolvedUpdatePolicy>,
    /// The root flags as typed, before any ambient `OCX_*` was folded in.
    root_flags: RootFlags,
    /// The `__OCX_ENV_STATE` this process received, decoded on first use.
    inherited: std::sync::OnceLock<Inherited>,
    written_policy: [std::sync::OnceLock<PolicyLayer>; 2],
    env_slot: std::sync::OnceLock<(PolicyLayer, Vec<Disagreement>)>,
    /// The `OCX_BINARY_PIN` value for this process's children, resolved once at init.
    binary_pin: Option<std::path::PathBuf>,
    /// Which choice made this version run, and the command line as typed.
    chosen: Chosen,
    /// What a child is told about where this ocx and the installed one lie.
    ocx_files: OcxFiles,
}

/// The level for this process's log. The download ahead of a handover adds no line of its own to the started
/// version's output, unless an option or the log environment asks for one.
fn console_level(options: &ContextOptions) -> Option<crate::tracing_init::LogLevel> {
    let asked = ocx_env::OCX_LOG_CONSOLE.get_raw().is_some()
        || ocx_env::OCX_LOG_LEVEL.get_raw().is_some()
        || ocx_env::RUST_LOG.get().is_some();
    options
        .log_level
        .or_else(|| (options.download_only && !asked).then_some(crate::tracing_init::LogLevel::Warn))
}

/// The local entry that left the registry of ocx without a package index, named in the refusal.
fn ocx_sh_removed_by(
    config: &ocx_config::Config,
    local_mirrors: Option<&std::collections::HashMap<String, ocx_config::mirror::MirrorConfig>>,
) -> Option<String> {
    let identifier = ocx_oci::ocx_cli_identifier();
    let registry = identifier.registry();
    let entry = config.registries.as_ref()?.get(registry)?;
    if super::index_check::index_suppressed_by_local_mirror(entry, registry, local_mirrors) {
        return Some(format!("[mirrors.\"{registry}\"]"));
    }
    (entry.index.as_deref() == Some("")).then(|| format!("[registries.\"{registry}\"] index = \"\""))
}

/// The inputs of one config load that a later reload must repeat exactly.
#[derive(Clone)]
struct ConfigReplay {
    explicit_path: Option<PathBuf>,
    received_list: Option<std::ffi::OsString>,
    tolerate_retired_snapshot: bool,
}

/// The two `[managed]` gates `Context::try_init` needs, named so the adjacent `bool`s cannot
/// be transposed.
pub struct ManagedConfigGate {
    /// Fail closed with `SnapshotRequired` (exit 78) when `required = true` and no matching
    /// snapshot exists (`adr_managed_config_tier.md` Decision E). `false` for `ocx config update`
    /// and the `self`/static commands, which must stay reachable to fix that state.
    pub enforce_required: bool,
    /// `true` only for `ocx config setup`, `ocx config update` and `ocx self setup`, which can adopt
    /// a new managed source with no seed and so need the fetch client even when none resolves.
    pub onboarding: bool,
    /// `true` only for `ocx shell state`, which reports in every reportable state: a received
    /// `config_path` whose file has vanished is skipped (the report carries a note) instead of failing
    /// as a missing `--config` would (exit 79).
    pub tolerate_vanished_received_config: bool,
    /// `true` only for `ocx config update`: a managed snapshot still carrying the retired
    /// `[trust.sigstore]` table loads with one warning, or the refresh that replaces it could never run.
    pub tolerate_retired_snapshot: bool,
    /// `true` only for `ocx patch freeze`, which records what this machine has pinned: an active
    /// `OCX_PATCH_SNAPSHOT` would make it copy (and overwrite) its own input.
    pub ignore_patch_snapshot: bool,
}

/// The `[managed]` required gate over the loader's load decision (ADR 7.8.4).
///
/// A required tier with no usable snapshot fails closed. When the cause is a chain that needs a newer
/// `ocx`, the failure is 82 (`config_requires_newer_ocx`) rather than 78; a host with a matching legacy
/// snapshot never reaches it, since that snapshot satisfies the gate and the loader warned once.
fn managed_tier_gate(
    resolved: Option<ocx_config::managed::ResolvedManagedConfig>,
    state: ocx_config::managed::ManagedSnapshotState,
    chain_unusable: Option<&ocx_config::chain_state::ChainUnusable>,
    enforce_required: bool,
) -> anyhow::Result<Option<ocx_config::managed::ResolvedManagedConfig>> {
    use ocx_config::managed::ManagedConfigError;

    let Some(resolved) = resolved else {
        return Ok(None);
    };
    use ocx_config::chain_state::ChainUnusable;

    match ocx_config::managed::enforce_required_snapshot(resolved, state) {
        Ok(resolved) => Ok(Some(resolved)),
        Err(_) if !enforce_required => Ok(None),
        Err(error @ ManagedConfigError::SnapshotRequired { .. }) => match chain_unusable {
            Some(ChainUnusable::RequiresUnmet { reference, refusal }) => {
                Err(anyhow::Error::new(ManagedConfigError::RequiresNewerOcx {
                    reference: reference.clone(),
                    refusal: refusal.clone(),
                }))
            }
            _ => Err(anyhow::Error::new(error)),
        },
        Err(error) => Err(anyhow::Error::new(error)),
    }
}

/// The seed the chain host refreshes: the ungated target for a command the required gate does not fence
/// (`config update` and `config upgrade` run before any snapshot exists), the gated tier otherwise.
fn chain_host_seed(
    enforce_required: bool,
    resolved: Option<ocx_config::managed::ResolvedManagedConfig>,
    gated: Option<ocx_config::managed::ResolvedManagedConfig>,
) -> Option<ocx_config::managed::ResolvedManagedConfig> {
    if enforce_required { gated } else { resolved }
}

/// Splits a received `OCX_CONFIG` list into the entries to load, rejoined as a list, and the entries
/// whose files are gone. Empty entries are dropped as the loader drops them.
async fn without_vanished_entries(list: &Path) -> anyhow::Result<(Option<std::ffi::OsString>, Vec<PathBuf>)> {
    let mut kept = Vec::new();
    let mut vanished = Vec::new();
    for entry in std::env::split_paths(list).filter(|entry| !entry.as_os_str().is_empty()) {
        if received_config_is_missing(&entry).await {
            vanished.push(entry);
        } else {
            kept.push(entry);
        }
    }
    let kept = if kept.is_empty() {
        None
    } else {
        Some(std::env::join_paths(kept)?)
    };
    Ok((kept, vanished))
}

/// Whether the file is gone (`NotFound`); any other stat failure (permissions, I/O) is not "missing".
async fn received_config_is_missing(path: &std::path::Path) -> bool {
    is_not_found(tokio::fs::metadata(path).await.map(|_| ()))
}

fn is_not_found(stat: std::io::Result<()>) -> bool {
    matches!(stat, Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

impl Context {
    /// Builds the invocation's context.
    ///
    /// `telemetry` is the caller's export slot: `None` for a command that never sends. It is filled
    /// right after the extra CA roots resolve, so an error later in this function still leaves a
    /// slot the caller can finish. The seam never fills it.
    pub async fn try_init(
        options: &ContextOptions,
        color_config: ColorModeConfig,
        managed_config_gate: ManagedConfigGate,
        telemetry: Option<&mut Option<ocx_telemetry::Slot>>,
    ) -> anyhow::Result<Context> {
        // Created before the subscriber, or log lines can tear a rendered bar. `in_seam` brings its
        // own scoped subscriber, so it skips every process-global below.
        let in_seam = super::in_seam();
        let progress = if !in_seam && ocx_console::ProgressMode::detect().stderr && !options.quiet {
            ocx_console::progress::ProgressManager::stderr()
        } else {
            ocx_console::progress::ProgressManager::disabled()
        };

        if !in_seam {
            crate::tracing_init::LogSettings::default()
                .with_console_level(console_level(options))
                .with_stderr_color(color_config.stderr)
                .init_with_progress(&progress)?;
        }

        log::debug!("Creating context with options: {:?}", options);

        // Before any other read, so a refused spelling fails here and not as some later symptom.
        let mut env_notices = retired_env_notices()?;
        env_notices.extend(invalid_boolean_env_notices());

        // Decoded once for the whole process: the env slot below and every later accessor read it.
        let inherited = Inherited::from_process_env();
        // For the seams too far from `Context` to take it as a parameter (the loader, the project walk).
        install_received_policy(&inherited);
        let (env_slot, disagreements) =
            with_policy_inputs(&options.root_flags(), false, &inherited, |inputs| inputs.env_slot());
        if !in_seam {
            // Direct to stderr, once per process: the warnings name a field and never print a received value.
            for line in state_notices(&inherited, &disagreements) {
                if !ocx_util::diagnostics::keep(format_args!("{line}")) {
                    eprintln!("{line}");
                }
            }
            if matches!(inherited, Inherited::Unreadable { .. }) && !ocx_util::diagnostics::is_held() {
                UNREADABLE_NOTICED.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }

        // Fills the host-libc cache `Platform::current()` reads; local-only, so it runs offline too.
        if !in_seam {
            ocx_oci::HostCapabilities::detect_and_cache(
                ocx_config::home::default_ocx_root()
                    .map(|root| ocx_store::file_structure::StateStore::new(root.join("state")).host_capabilities_file())
                    .as_deref(),
            )
            .await;
        }

        if options.offline && options.remote {
            // `--offline` overrides `--remote`, so the pair is accepted as pinned-only mode.
            log::info!(
                "--offline --remote: pinned-only mode - tag and catalog lookups will not contact a source. \
                 Tag-addressed resolution attempts must be satisfied locally or by digest-pinned identifiers."
            );
        }

        let project_path = options.project.clone();

        let cwd = ocx_env::current_dir()?;
        // `--config` ▸ an explicitly set `OCX_CONFIG` (which the loader reads itself) ▸ the path the parent
        // ocx passed down, which joins only when neither is set.
        let mut skipped_received_config = Vec::new();
        let received_config_list = if ocx_env::OCX_CONFIG.get_raw().is_some() || options.config.is_some() {
            None
        } else {
            match env_slot.policy.config_path.as_deref() {
                // Only entries the parent handed down are tolerated; an explicit `--config` still fails (79).
                Some(list) if managed_config_gate.tolerate_vanished_received_config => {
                    let (kept, vanished) = without_vanished_entries(list).await?;
                    skipped_received_config = vanished;
                    kept
                }
                other => other.map(|list| list.as_os_str().to_owned()),
            }
        };
        let config_replay = ConfigReplay {
            explicit_path: options.config.clone(),
            received_list: received_config_list.clone(),
            tolerate_retired_snapshot: managed_config_gate.tolerate_retired_snapshot,
        };
        let requires_gate = OcxRequiresGate::new(super::version());
        let config_inputs = ConfigInputs {
            explicit_path: options.config.as_deref(),
            explicit_project_path: options.project.as_deref(),
            received_config_list: received_config_list.as_deref(),
            cwd: Some(&cwd),
            requires_gate: &requires_gate,
        };
        let loaded_config = if managed_config_gate.tolerate_retired_snapshot {
            ConfigLoader::load_with_local_view_tolerating_retired_snapshot(config_inputs).await?
        } else {
            ConfigLoader::load_with_local_view(config_inputs).await?
        };
        // Before the fields move out: the host-local view is the only one document trust may read.
        let trust_inputs = ocx_package_manager::tasks::document_trust::TrustInputs::host_local(&loaded_config);
        let chain_unusable = loaded_config.chain_unusable.clone();
        let loaded_view = loaded_config.clone();
        let system_rule_sources = system_rule_sources(&loaded_config.base_tier_sources);
        let loaded_chain = loaded_config.chain;
        let config = loaded_config.merged;
        let local_only_config = loaded_config.local_only;
        let config_base = loaded_config.base;
        let config_overlay = loaded_config.overlay;
        let managed_config_snapshot = loaded_config.managed_config_snapshot;
        let resolved_managed_config = loaded_config.resolved_managed_config;
        let managed_snapshot_state = loaded_config.managed_snapshot_state;

        // The env tier of the three seams: the ambient variable, else what the parent ocx handed down.
        let seams = slot_seams(&env_slot).map_err(anyhow::Error::new)?;

        // Every plain-HTTP gate below shares this one set; a SYSTEM `insecure = false` clamps a received host too.
        let insecure_hosts = ocx_config::insecure::insecure_hosts(&config, &seams.insecure);

        // The registry role feeds only the OCI client's transport rewrite.
        let resolved_mirrors = ocx_config::mirror::resolve_mirror_map(&config, seams.mirrors.clone(), &insecure_hosts)
            .map_err(anyhow::Error::new)?;
        let mirror_map = ocx_oci::MirrorMap::new(resolved_mirrors.registry.clone());

        let printer = Printer::new(color_config.stdout, color_config.stderr);
        let ui = UserInterface::new(printer, !in_seam && console::Term::stderr().is_term(), options.quiet);
        for notice in env_notices {
            if !ocx_util::diagnostics::keep(format_args!("{notice}")) {
                ui.warn(notice);
            }
        }
        // Shared with the Context-free `ocx version` bypass so both pick the same default format.
        let api = options.build_api(color_config);

        // Fail-closed: a CA error aborts before any client is built.
        let extra_ca_env = ocx_env::OCX_EXTRA_CA_CERTS.get();
        let (extra_ca_tier_merged, extra_ca_tier_local) = (
            loaded_config.extra_ca_certs_tier,
            loaded_config.extra_ca_certs_tier_local,
        );
        // The local view differs from the merged one only when no env CA is set and the managed
        // tier supplied the key; otherwise it is a clone.
        let needs_walk =
            extra_ca_env.is_some() || config.extra_ca_certs.is_some() || config.extra_ca_certs_pem.is_some();
        let (config, local_only_config, extra_roots_merged, extra_roots_local) = if needs_walk {
            // A `JoinError` here is a panicked pool task, an I/O-class failure, never `NotFound`.
            tokio::task::spawn_blocking(move || {
                let merged = resolve_extra_roots(&config, extra_ca_env.as_deref(), extra_ca_tier_merged)?;
                let views_agree =
                    extra_ca_env.is_some() || extra_ca_tier_merged != Some(ocx_config::ConfigTier::Managed);
                let local = if views_agree {
                    merged.clone()
                } else {
                    resolve_extra_roots(&local_only_config, extra_ca_env.as_deref(), extra_ca_tier_local)?
                };
                Ok::<_, TlsError>((config, local_only_config, merged, local))
            })
            .await
            .map_err(|join| std::io::Error::other(format!("extra CA roots resolution task panicked: {join}")))??
        } else {
            (config, local_only_config, ExtraRoots::default(), ExtraRoots::default())
        };
        // Before the next fallible step, so a failure past this point still lets the caller export.
        let file_structure = file_structure::FileStructure::new();
        let mut activity_log = None;
        if !in_seam && let Some(slot) = telemetry {
            let decision = super::telemetry::decide(config.telemetry.as_ref(), options.offline).await;
            let arming = super::telemetry::arm(
                config.telemetry.as_ref(),
                decision,
                file_structure.state.telemetry_installation_id_file(),
                extra_roots_merged.clone(),
                &ui,
            );
            if arming.records_packages {
                activity_log = Some(ocx_package_manager::activity::ActivityLog::new());
            }
            *slot = Some(arming.slot);
        }
        let extra_roots_sigstore = extra_roots_merged.clone();
        #[cfg(test)]
        let sigstore_view = extra_roots_sigstore.clone();
        ocx_util::tls::install_sigstore_roots(extra_roots_sigstore);

        let (blob_lookup, cache_location) =
            build_blob_lookup(options, &env_slot, &config, &cwd, &file_structure).await?;
        let blob_lookup = std::sync::Arc::new(blob_lookup);

        // A plain-HTTP mirror needs its own host declared insecure; the scheme alone opts nothing
        // out (`adr_oci_registry_mirror.md`).
        let registry_client_cell: std::sync::Arc<std::sync::OnceLock<ocx_oci::Client>> =
            std::sync::Arc::new(std::sync::OnceLock::new());
        // Offline leaves the cell unbuilt, so `remote_client` is `None` and the manager stays offline.
        let (remote_client, oci_index) = if options.offline {
            (None, None)
        } else {
            let client = registry_client_cell
                .get_or_init(|| {
                    with_blob_lookup(
                        client_builder(&mirror_map, &progress, &insecure_hosts, &extra_roots_merged).build(),
                        &blob_lookup,
                    )
                })
                .clone();
            (
                Some(client.clone()),
                Some(ocx_index::OciIndex::new(ocx_index::OciIndexConfig { client })),
            )
        };
        // `--index` ▸ `OCX_INDEX` ▸ `$OCX_HOME/index` (`adr_index_indirection.md`). A redirected
        // home may be read-only, so its locks stay under `$OCX_HOME/locks`.
        let index_store = env_slot
            .policy
            .index_dir
            .clone()
            .map(|home| ocx_index::IndexStore::new(home).with_locks_root(file_structure.locks.clone()))
            .unwrap_or_else(|| ocx_index::IndexStore::machine_local(&file_structure));
        // Also gates the offline path: a committed root's yanked tag is refused on a local resolve.
        let allow_yanked = allow_yanked_setting(&inherited)?;
        let local_index = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: index_store.clone(),
        })
        .with_allow_yanked(allow_yanked)
        // Set on the local index, not per chain, so every chain built from it reads one SSRF
        // exemption; `--offline` builds no sources to carry it.
        .with_trusted_hosts(trusted_hosts_by_namespace(&config))
        // From config, not the built sources: `--offline` builds none, and an index-owned name must
        // still never be read at the host it spells.
        .with_index_namespaces(index_namespaces(&config, local_only_config.mirrors.as_ref()))
        // The dial-site SSRF guard needs a physical pointer's scheme to pick the proxy covering it.
        .with_insecure_hosts(insecure_hosts.clone());

        // Frozen keeps the remote source so digest-pinned content still fetches.
        let online_mode = Self::online_chain_mode(options.frozen, options.remote);
        // Read once: the catalog check, auto-verify and the recorded config must see the same value.
        let no_verify_env = bool_or_received(&ocx_env::OCX_NO_VERIFY, env_slot.policy.no_verify)?;
        let index_check = IndexCheckPosture::new(no_verify_env, config.sigstore.clone(), file_structure.state.clone())?;
        let checked_index_sources = Self::build_index_sources(
            remote_client.is_some(),
            &config,
            local_only_config.mirrors.as_ref(),
            &resolved_mirrors.index,
            &mirror_map,
            &insecure_hosts,
            &progress,
            &extra_roots_merged,
            &index_check,
        )?;
        let index_sources = index_check.resolved(&checked_index_sources, None);
        let refused_namespaces = if remote_client.is_some() {
            IndexCheckPosture::enforce_through_mirror(&config, local_only_config.mirrors.as_ref())
        } else {
            Vec::new()
        };
        let refusing = index_check.refusing_sources(&refused_namespaces, None);
        let (mode, sources) = Self::chain_mode_and_sources(oci_index.as_ref(), &index_sources, refusing, online_mode);
        // The blob store lets an installed tool's leaf manifest resolve offline: an absent dispatch
        // object recovers from it before any source walk.
        let selected_index = ocx_index::Index::from_chained_with_content_store(
            local_index.clone(),
            sources,
            mode,
            file_structure.blobs.clone(),
        )
        .with_blob_lookup(blob_lookup.clone());

        let default_registry = env_slot.policy.default_registry.clone().unwrap_or_else(|| {
            config
                .resolved_default_registry()
                .map(str::to_owned)
                .unwrap_or_else(|| ocx_oci::DEFAULT_REGISTRY.into())
        });

        // `no_patches` is never grafted onto this tier, or it turns ambient and is re-forwarded over
        // `OCX_PATCHES` into unrelated children.
        // `OCX_PATCHES` is the farthest statement (ADR § 7.13): a value that does not parse is an
        // error only when no tier decided the world, as 0.6.x reads it only without a registry.
        let env_patches = ocx_config::patch::patches_from_env();
        let tier_decides = ocx_config::patch::patch_world(config.patches.as_ref(), false, None).decided_by != "none";
        let env_patches = if tier_decides {
            env_patches.unwrap_or(None)
        } else {
            env_patches.map_err(anyhow::Error::new)?
        };
        let resolved_patches = match ocx_config::patch::resolve_patch_config(&config).map_err(anyhow::Error::new)? {
            Some(resolved) => Some(resolved),
            None => env_patches.clone(),
        };

        // `OCX_PATCH_SNAPSHOT` is the sole selector, orthogonal to `--frozen`.
        let patch_snapshot_path = match ocx_env::OCX_PATCH_SNAPSHOT.get_raw() {
            _ if managed_config_gate.ignore_patch_snapshot => None,
            Some(raw) => raw.into_string().ok().map(PathBuf::from),
            None => env_slot.policy.patch_snapshot_path.clone(),
        };
        let loaded_patch_snapshot = if let Some(ref path) = patch_snapshot_path {
            // A set variable naming no file fails closed like a malformed one: reading it as "no snapshot"
            // would let `ocx clean` collect everything the snapshot was meant to keep.
            let loaded = ocx_package_manager::patch::snapshot::SnapshotDocument::read(path)
                .await
                .map_err(anyhow::Error::new)?;
            if loaded.is_none() {
                return Err(anyhow::Error::new(ocx_package_manager::Error::from(
                    ocx_package_manager::patch::PatchError::SnapshotMalformed {
                        path: path.display().to_string(),
                        detail: "no such file; `OCX_PATCH_SNAPSHOT` names it".to_owned(),
                    },
                )));
            }
            loaded
        } else {
            None
        };
        let snapshot_version = loaded_patch_snapshot
            .as_ref()
            .map(|(document, _)| document.version() as u32);
        // A version 3 snapshot selects the rule-set world; only a version 2 one feeds the descriptor composer.
        let (patch_snapshot, patch_snapshot_v3, patch_snapshot_digest) = match loaded_patch_snapshot {
            Some((ocx_package_manager::patch::snapshot::SnapshotDocument::V2(snapshot), digest)) => {
                (Some(snapshot), None, Some(digest))
            }
            Some((ocx_package_manager::patch::snapshot::SnapshotDocument::V3(snapshot), digest)) => {
                (None, Some(snapshot), Some(digest))
            }
            None => (None, None, None),
        };
        let env_patch_statement = env_patches.is_some();
        let patch_world =
            ocx_config::patch::patch_world(config.patches.as_ref(), env_patch_statement, snapshot_version);
        // Always attached: the world decision is `patch why`'s answer even when nothing composes.
        let patch_v2 = ocx_package_manager::tasks::patch_discovery::PatchV2::from_host(
            ocx_package_manager::tasks::patch_discovery::PatchV2Inputs {
                decision: patch_world.clone(),
                sources: config
                    .patches
                    .as_ref()
                    .map(|patches| patches.sources.clone())
                    .unwrap_or_default(),
                system_sources: system_rule_sources,
                facts: config.facts.as_ref().map(|facts| facts.0.clone()).unwrap_or_default(),
                trust: trust_inputs.clone(),
                host_local: &local_only_config,
                chain: loaded_chain.as_ref(),
                snapshot: patch_snapshot_v3,
                fallback: chain_unusable.as_ref().map(ToString::to_string),
                default_registry: &default_registry,
            },
        )?;

        // Captured raw: the per-command flags fold on top later (see the `records_config` field).
        let records_config = config.records.clone().unwrap_or_default();
        let records_env = seams.records_env;

        // `OCX_NO_CONFIG=1` is hermetic: it also suppresses the env override read here.
        let no_config = bool_or_received(&ocx_env::OCX_NO_CONFIG, env_slot.policy.no_config)?;
        let managed_config_env_override = if no_config {
            None
        } else {
            match ocx_env::OCX_MANAGED_CONFIG.get_raw() {
                Some(raw) => raw.into_string().ok(),
                None => env_slot.policy.managed_config.clone(),
            }
        };

        // The fetch client uses the local-only mirror view, or the payload's own `[mirrors]` could
        // redirect its own fetch. Built only when a source resolves: it costs a bundled-CA conversion.
        let has_managed_source = managed_config_env_override
            .as_deref()
            .is_some_and(|source| !source.is_empty())
            || config
                .managed
                .as_ref()
                .and_then(|managed| managed.source.as_deref())
                .is_some_and(|source| !source.is_empty());
        // Onboarding commands need the client with no source yet; `ocx self activate` is not one,
        // since it runs on every shell startup.
        // Rule-set admission and sync fetch through the same client.
        let needs_managed_config_client = has_managed_source || managed_config_gate.onboarding || patch_v2.composes();
        let managed_config_client = if options.offline || !needs_managed_config_client {
            None
        } else {
            Some(build_managed_config_client(
                &local_only_config,
                seams.mirrors.clone(),
                &seams.insecure,
                &progress,
                &extra_roots_local,
            )?)
        };

        // Resolved once in the loader from the local-only view (`adr_managed_config_tier.md`
        // Decision A). The loader swallows a resolution error, so a configured-but-unresolvable seed
        // re-resolves here only to surface the typed error (exit 78).
        let resolved_managed_target = match resolved_managed_config {
            Some(resolved) => Some(resolved),
            None if has_managed_source => {
                ocx_config::managed::resolve_managed_target(&config, managed_config_env_override.as_deref())?
            }
            None => None,
        };

        // One loader-reported state feeds both consumers below, so no consumer reads an
        // identity-mismatched snapshot as current and the required gate cannot drift from the merge.
        let snapshot_identity_matches = managed_snapshot_state != ocx_config::managed::ManagedSnapshotState::Unmatched;

        // Identity alone is not the gate: a payload that failed to parse contributes nothing, so it
        // must not satisfy a required tier.
        // The chain host needs the seed even when the gate yields no snapshot tier: that absent snapshot
        // is the state a first `config update` adopts the seed from.
        let chain_seed = resolved_managed_target.clone();
        let managed_config = managed_tier_gate(
            resolved_managed_target,
            managed_snapshot_state,
            chain_unusable.as_ref(),
            managed_config_gate.enforce_required,
        )?;

        // Only the identity-matched snapshot is exposed; an unparseable one still surfaces so
        // `config update --check` can diagnose it.
        let managed_config_snapshot = managed_config_snapshot.filter(|_| snapshot_identity_matches);

        // A chain document is verified under the host-local view alone: its mirrors, CAs and `[sigstore]` tables
        // would otherwise vouch for themselves.
        let document_auto_verify = if has_managed_source || patch_v2.composes() {
            let client = match &managed_config_client {
                Some(client) => client.clone(),
                None => build_managed_config_client(
                    &local_only_config,
                    seams.mirrors.clone(),
                    &seams.insecure,
                    &progress,
                    &extra_roots_local,
                )?,
            };
            Some(ocx_package_manager::AutoVerify::new(build_auto_verify(
                local_only_config.trust_policies().to_vec(),
                local_only_config.clone(),
                local_only_config.sigstore.clone(),
                &client,
                options.offline,
                file_structure.state.clone(),
                // A document has no opt-out.
                false,
            )?))
        } else {
            None
        };
        let chain_host =
            chain_host_seed(managed_config_gate.enforce_required, chain_seed, managed_config.clone()).map(|seed| {
                ocx_package_manager::tasks::config_chain::ChainHost {
                    seed,
                    trust: trust_inputs.clone(),
                    running_version: super::version().to_owned(),
                }
            });

        let manager = ocx_package_manager::PackageManager::new(
            file_structure.clone(),
            selected_index.clone(),
            remote_client.clone(),
            &default_registry,
        )
        .with_progress(progress.clone())
        .with_patches(resolved_patches.clone())
        .with_protection(package_protection(config.packages.as_ref()))
        .with_patch_snapshot(patch_snapshot)
        .with_patch_v2(Some(patch_v2))
        .with_chain_host(chain_host)
        .with_document_auto_verify(document_auto_verify)
        .with_managed_config_client(managed_config_client)
        .with_blob_lookup(blob_lookup.clone())
        // Companion and site-patch lookups must read the same (`--index`-redirected) store.
        .with_index(index_store)
        // The proof of an ocx's origin reads only these, never the local index or a project's files.
        .with_index_sources(IndexSources {
            sources: index_sources.clone(),
            ocx_sh_removed_by: ocx_sh_removed_by(&config, local_only_config.mirrors.as_ref()),
            frozen: options.frozen,
        });

        // Attached once on the shared manager so every install surface inherits auto-verify.
        let operator_policies = config.trust_policies().to_vec();
        // Always constructed: an index-declared publisher covers a package no policy names.
        let auto_verify = {
            let client = registry_client_cell
                .get_or_init(|| {
                    with_blob_lookup(
                        client_builder(&mirror_map, &progress, &insecure_hosts, &extra_roots_merged).build(),
                        &blob_lookup,
                    )
                })
                .clone();
            ocx_package_manager::AutoVerify::new(build_auto_verify(
                operator_policies,
                config.clone(),
                config.sigstore.clone(),
                &client,
                options.offline,
                file_structure.state.clone(),
                no_verify_env,
            )?)
        };
        let manager = manager.with_auto_verify(Some(auto_verify));
        let manager = match activity_log {
            Some(log) => manager.with_activity_log(log),
            None => manager,
        };

        ocx_package_manager::tasks::use_version::set_running_version(super::version());

        // Pins child spawns to this binary via `OCX_BINARY_PIN`; on failure the child's
        // `${OCX_BINARY_PIN:-ocx}` degrades to a `$PATH` lookup.
        let running = std::env::current_exe()
            .inspect_err(|e| log::warn!("Could not resolve current exe: {e}"))
            .ok();
        let ocx_files = OcxFiles::locate(&file_structure, running.as_deref()).await;
        let binary_pin = {
            let file_structure = file_structure.clone();
            tokio::task::spawn_blocking(move || {
                ocx_package_manager::launcher::binary_pin_value(&file_structure, running.as_deref())
            })
            .await
            .map_err(|join| std::io::Error::other(format!("binary pin task panicked: {join}")))?
        };
        if !in_seam {
            // Process-global, set once: every helper this process spawns gets a fixed state, not the ambient one.
            let home = std::path::absolute(file_structure.root()).ok();
            docker_credential::set_helper_env(helper_env_pairs(home, binary_pin.as_deref()));
        }
        let self_exe = binary_pin.clone().unwrap_or_else(|| std::path::PathBuf::from("ocx"));
        let mut recorded_config = RecordedConfig::new(self_exe);
        recorded_config.offline = options.offline;
        recorded_config.remote = options.remote;
        recorded_config.frozen = options.frozen;
        // The merged pre-role-parse map, as the parent's transport used it.
        recorded_config.mirrors = resolved_mirrors.merged.into_iter().collect();
        recorded_config.managed_config_source = managed_config.as_ref().map(|resolved| resolved.source.to_string());
        // Only the env opt-out is recorded; `--no-verify` is a one-shot choice.
        recorded_config.no_verify = no_verify_env;
        check_global_project_exclusivity(options.global, options.project.is_some())?;
        check_frozen_remote_exclusivity(options.frozen, options.remote)?;
        // Resolved here so a refused root exits 78 on every command, read-only ones included; mapped
        // through `ConfigError` so `classify_error` reaches it via `source()`.
        let toolchain_root = ocx_config::ToolchainRoot::resolve(&config).map_err(ocx_config::error::Error::from)?;
        let concurrency = resolve_concurrency(options.jobs);

        let retention = config
            .cache
            .as_ref()
            .map(|cache| cache.retention.clone())
            .unwrap_or_default();

        Ok(Context(Box::new(ContextState {
            blob_lookup,
            cache_location,
            retention,
            remote_client,
            oci_index,
            index_sources,
            checked_index_sources,
            refused_namespaces,
            index_check,
            registry_client_cell,
            mirror_map,
            offline: options.offline,
            project_path,
            file_structure,
            api,
            ui,
            local_index,
            default_index: selected_index,
            manager,
            default_registry,
            config_trust: config.trust.clone().unwrap_or_default(),
            config_sigstore: config.sigstore.clone(),
            global: options.global,
            recorded_config,
            skipped_received_config,
            toolchain_root,
            concurrency,
            progress,
            config,
            config_base,
            config_overlay,
            loaded_config: loaded_view,
            config_replay,
            local_mirrors: local_only_config.mirrors.clone(),
            managed_config_env_override,
            insecure_hosts,
            managed_config_snapshot,
            patch_snapshot_digest,
            trust_inputs,
            patch_world,
            records_config,
            records_env,
            extra_roots_merged,
            extra_roots_local,
            #[cfg(test)]
            extra_roots_sigstore: sigstore_view,
            update_policy: std::sync::OnceLock::new(),
            root_flags: options.root_flags(),
            inherited: std::sync::OnceLock::from(inherited),
            written_policy: Default::default(),
            env_slot: std::sync::OnceLock::new(),
            binary_pin,
            chosen: Chosen::default(),
            ocx_files,
        })))
    }

    /// Fold this invocation's `[records]` tiers with `args` (the command's `--records-dir` /
    /// `--records-name`, or [`RecordsOptions::default`]) into a recording policy.
    ///
    /// # Errors
    ///
    /// [`RecordsError`](ocx_package_manager::record::RecordsError) (exit 78) when the winning
    /// filename template is malformed, raised before any child starts.
    pub fn records(
        &self,
        args: ocx_package_manager::record::RecordsOptions,
    ) -> Result<ocx_package_manager::record::RecordingPolicy, ocx_package_manager::record::RecordsError> {
        ocx_package_manager::record::resolve_records(self.records_config.clone(), self.records_env.clone(), args)
    }

    /// Shared span-free progress manager; wrap long operations in its guards.
    pub fn progress(&self) -> &ocx_console::progress::ProgressManager {
        &self.progress
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    /// The blob directories and cache every digest-addressed read consults; empty when none is configured.
    pub fn blob_lookup(&self) -> &std::sync::Arc<ocx_oci::blob_lookup::BlobLookup> {
        &self.blob_lookup
    }

    /// The cache directory in use, from whichever source named it; `None` when none is set.
    pub fn cache_location(&self) -> Option<&ocx_oci::blob_lookup::CacheLocation> {
        self.cache_location.as_ref()
    }

    /// The `[cache]` limit keys of the merged config, invalid values included.
    pub fn retention(&self) -> &ocx_config::retention::RetentionConfig {
        &self.retention
    }

    /// The explicit `--project` / `OCX_PROJECT` path, if any; pass it to `ProjectConfig::resolve`
    /// so the flag is not silently discarded.
    pub fn project_path(&self) -> Option<&Path> {
        self.project_path.as_deref()
    }

    /// The validated `toolchain_dir` root, or `None` for the in-project `<project>/.ocx/toolchain`
    /// default. Ignored by the global tier.
    #[must_use]
    pub fn toolchain_root(&self) -> Option<&ocx_config::ToolchainRoot> {
        self.toolchain_root.as_ref()
    }

    /// Which toolchain tree this invocation renders and, for a project, its canonical directory.
    ///
    /// That path keys both the render and consent stamps, so a second spelling would file one
    /// project under two `state/projects/<key>/` directories.
    ///
    /// # Errors
    ///
    /// The canonicalisation's I/O failure, with the path attached. Derive the scope before
    /// committing anything, so a failure leaves nothing half-done.
    pub async fn toolchain_render_scope(
        &self,
        config_path: &Path,
    ) -> anyhow::Result<ocx_store::file_structure::RenderStampScope> {
        use ocx_store::file_structure::RenderStampScope;

        if self.global() {
            return Ok(RenderStampScope::Global);
        }
        let path = config_path.to_path_buf();
        let directory = tokio::task::spawn_blocking(move || {
            ocx_project::consent::canonical_project_dir(&path)
                .map_err(|error| ocx_util::error::FileError::new(path, error))
        })
        .await??;
        Ok(RenderStampScope::Project(directory))
    }

    /// Whether `--global` selected `$OCX_HOME/ocx.toml`; exclusive with an
    /// explicit project (see [`check_global_project_exclusivity`]).
    pub fn global(&self) -> bool {
        self.global
    }

    pub fn remote_client(&self) -> Result<&ocx_oci::Client, ocx_package_manager::Error> {
        self.remote_client
            .as_ref()
            .ok_or(ocx_package_manager::Error::OfflineMode)
    }

    pub fn oci_index(&self) -> Result<&ocx_index::OciIndex, ocx_package_manager::Error> {
        self.oci_index.as_ref().ok_or(ocx_package_manager::Error::OfflineMode)
    }

    pub fn local_index(&self) -> &ocx_index::LocalIndex {
        &self.local_index
    }

    /// Every `index.ocx.sh`-protocol source; empty under `--offline`.
    pub fn index_sources(&self) -> &[ocx_index::OcxIndex] {
        &self.index_sources
    }

    pub fn default_index(&self) -> &ocx_index::Index {
        &self.default_index
    }

    /// The default-mode resolution chain, for callers building an [`Index`] over another content
    /// store (`ocx patch test`'s scratch root).
    ///
    /// Sharing it keeps one identifier from naming two artifacts in one invocation, and it keeps
    /// the invocation's ceiling so `--frozen` still refuses an unindexed tag (exit 81).
    pub fn chain_sources(&self) -> (ocx_index::ChainMode, Vec<ocx_index::Index>) {
        let online_mode = Self::online_chain_mode(self.recorded_config.frozen, self.recorded_config.remote);
        let refusing = self.index_check.refusing_sources(&self.refused_namespaces, None);
        Self::chain_mode_and_sources(self.oci_index.as_ref(), &self.index_sources, refusing, online_mode)
    }

    /// The online policy ceiling. `--offline` is not an arm: it leaves the remote index unbuilt.
    fn online_chain_mode(frozen: bool, remote: bool) -> ocx_index::ChainMode {
        if frozen {
            ocx_index::ChainMode::Frozen
        } else if remote {
            ocx_index::ChainMode::Remote
        } else {
            ocx_index::ChainMode::Default
        }
    }

    /// Index for `ocx update`: resolves tags live under the `--offline` / `--frozen` ceilings and
    /// never commits tag pointers to the shared local index (`adr_toolchain_update_family.md`).
    pub fn update_index(&self) -> ocx_index::Index {
        let online_mode = if self.recorded_config.frozen {
            ocx_index::ChainMode::Frozen
        } else {
            ocx_index::ChainMode::Remote
        };
        let refusing = self.index_check.refusing_sources(&self.refused_namespaces, None);
        let (mode, sources) =
            Self::chain_mode_and_sources(self.oci_index.as_ref(), &self.index_sources, refusing, online_mode);
        ocx_index::Index::from_chained_lock_scoped(self.local_index.clone(), sources, mode)
    }

    /// Mode and sources come from one value, so `--offline` never pairs with a built remote.
    ///
    /// `refusing` sources lead the chain: authoritative for their namespace, they stop a read before the
    /// registry catch-all could answer it through the mirror.
    fn chain_mode_and_sources(
        oci_index: Option<&ocx_index::OciIndex>,
        index_sources: &[ocx_index::OcxIndex],
        refusing: Vec<ocx_index::Index>,
        online_mode: ocx_index::ChainMode,
    ) -> (ocx_index::ChainMode, Vec<ocx_index::Index>) {
        match oci_index {
            None => (ocx_index::ChainMode::Offline, Vec::new()),
            Some(remote) => {
                let mut sources = refusing;
                sources.reserve(index_sources.len() + 1);
                // Index sources register before the registry, so an index-bearing namespace resolves through
                // the verified two-hop path and yank gate, never a same-named registry.
                for source in index_sources {
                    sources.push(ocx_index::Index::from_source(source.clone()));
                }
                sources.push(ocx_index::Index::from_remote(remote.clone()));
                (online_mode, sources)
            }
        }
    }

    /// One `index.ocx.sh`-protocol source per [`is_published_namespace`] namespace, sorted for a
    /// deterministic chain order.
    ///
    /// The single place index clients are minted: a plain-`http://` base is refused unless its
    /// host is in `insecure_hosts`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the resolved inputs one invocation settles once: the mode, both mirror views, the two trust sets and the progress sink"
    )]
    fn build_index_sources(
        online: bool,
        config: &ocx_config::Config,
        local_mirrors: Option<&std::collections::HashMap<String, ocx_config::mirror::MirrorConfig>>,
        mirrors_index: &std::collections::BTreeMap<String, ocx_oci::client::mirror_map::ParsedMirror>,
        registry_mirrors: &ocx_oci::MirrorMap,
        insecure_hosts: &[String],
        progress: &ocx_console::progress::ProgressManager,
        extra_roots: &ExtraRoots,
        index_check: &IndexCheckPosture,
    ) -> anyhow::Result<Vec<ocx_index::OcxIndex>> {
        if !online {
            return Ok(Vec::new());
        }
        let Some(registries) = config.registries.as_ref() else {
            return Ok(Vec::new());
        };

        let mut namespaces: Vec<&String> = registries
            .iter()
            .filter(|(namespace, entry)| is_published_namespace(entry, namespace, local_mirrors))
            .map(|(namespace, _)| namespace)
            .collect();
        namespaces.sort();

        let allow_yanked = allow_yanked_setting(&Inherited::from_process_env())?;
        let mut sources = Vec::with_capacity(namespaces.len());
        for namespace in namespaces {
            // Pins the connect address so a root `repository` host cannot rebind between validate and
            // connect; per namespace, never unioned, so one exemption cannot widen another's.
            let trusted_hosts = trusted_hosts_for(config, namespace);
            let client = client_builder(registry_mirrors, progress, insecure_hosts, extra_roots)
                .ssrf_guard(trusted_hosts.clone())
                .build();
            // `resolve_base_url` settles the transport with the scheme; choosing one here re-derives it.
            let base =
                ocx_index::OcxIndex::resolve_base_url(config, namespace, mirrors_index, insecure_hosts, extra_roots)?;
            let source = ocx_index::OcxIndex::new(ocx_index::OcxIndexConfig {
                transport: base.transport,
                base_url: base.url,
                namespace: namespace.clone(),
                client,
                allow_yanked,
                trusted_hosts,
                insecure_hosts: insecure_hosts.to_vec(),
                proxy_rules: ocx_oci::ssrf::proxy_rules(),
            });
            sources.push(index_check.attach(source, namespace, registries.get(namespace))?);
        }
        Ok(sources)
    }

    /// The published-index source for `namespace`, built without any `[mirrors]` index override so
    /// a read names the canonical index. `None` when the namespace has no index.
    pub fn canonical_index_source(&self, namespace: &str) -> anyhow::Result<Option<ocx_index::OcxIndex>> {
        // The namespace's index is pulled off by a registry mirror, so naming the registry here would read
        // it through the mirror unchecked.
        if self.index_check.enabled(None) && self.refused_namespaces.iter().any(|refused| refused == namespace) {
            return Err(ocx_index::error::Error::IndexCatalogThroughMirror {
                namespace: namespace.to_owned(),
            }
            .into());
        }
        let sources = Self::build_index_sources(
            true,
            &self.config,
            self.local_mirrors.as_ref(),
            &std::collections::BTreeMap::new(),
            &self.mirror_map,
            &self.insecure_hosts,
            &self.progress,
            &self.extra_roots_merged,
            &self.index_check,
        )?;
        let sources = self.index_check.resolved(&sources, None);
        Ok(sources.into_iter().find(|source| source.namespace() == namespace))
    }

    pub fn default_registry(&self) -> &str {
        &self.default_registry
    }

    /// Operator-tier trust policies from the merged `config.toml`, authoritative over the
    /// project `ocx.toml` in `ocx package verify`.
    pub fn config_trust_policies(&self) -> &[ocx_trust::TrustPolicy] {
        &self.config_trust.policy
    }

    /// Operator-tier `[sigstore."<authority>"]` tables from the merged `config.toml`.
    pub fn config_trust_sigstore(&self) -> Option<&ocx_trust::SigstoreInstances> {
        self.config_sigstore.as_ref()
    }

    /// Hosts this invocation may contact over plain HTTP; take this rather than re-deriving it.
    pub fn insecure_hosts(&self) -> &[String] {
        &self.insecure_hosts
    }

    /// The Sigstore view this context installed process-wide, for tests that cannot read the first-wins global.
    #[cfg(test)]
    pub(crate) fn extra_roots_sigstore(&self) -> &ExtraRoots {
        &self.extra_roots_sigstore
    }

    /// The merged extra-CA view, for clients built outside [`Self::try_init`] (the forge clients).
    pub fn extra_roots_merged(&self) -> &ExtraRoots {
        &self.extra_roots_merged
    }

    /// The local-only extra-CA view: the managed-config fetch client's trust set.
    pub fn extra_roots_local(&self) -> &ExtraRoots {
        &self.extra_roots_local
    }

    /// The recipe every registry client of this invocation is built from, so a command's own
    /// client adds only what differs and cannot drift from [`Self::remote_client`]. Only the
    /// managed-config fetch client uses the local view ([`build_managed_config_client`]).
    #[must_use]
    pub fn client_builder(&self) -> ocx_oci::ClientBuilder {
        client_builder(
            &self.mirror_map,
            &self.progress,
            &self.insecure_hosts,
            &self.extra_roots_merged,
        )
    }

    /// The SSRF exemption `registry` declares in the merged config, or none.
    #[must_use]
    pub fn trusted_hosts_for(&self, registry: &str) -> Vec<String> {
        trusted_hosts_for(&self.config, registry)
    }

    /// A [`Publisher`] on the shared client recipe, SSRF-pinned with exactly `registry`'s exemption.
    ///
    /// The one constructor for `ocx package announce` and `ocx package claim`, which both dial a
    /// repository taken from remote-controlled data; a second recipe could lose the pin.
    #[must_use]
    pub fn guarded_publisher(&self, registry: &str) -> Publisher {
        Publisher::new(
            self.client_builder()
                .ssrf_guard(self.trusted_hosts_for(registry))
                .build(),
        )
    }

    pub fn file_structure(&self) -> &file_structure::FileStructure {
        &self.file_structure
    }

    pub fn api(&self) -> &api::Api {
        &self.api
    }

    pub fn ui(&self) -> &UserInterface {
        &self.ui
    }

    pub fn manager(&self) -> &ocx_package_manager::PackageManager {
        &self.manager
    }

    /// Whether verification runs for a command whose `--verify` / `--no-verify` resolved to `flag`: the
    /// flag, else `OCX_NO_VERIFY`, else on. One ladder for the signed-catalog check and package signatures.
    pub fn verify_enabled(&self, flag: Option<bool>) -> bool {
        self.index_check.enabled(flag)
    }

    /// Every index source with its signed-catalog check dropped or kept as `flag` resolves it.
    ///
    /// Prints the one bypass warning when a check was actually dropped. The dropped check never touches the
    /// recorded expiry bound, since the source it ran through is a clone without it.
    pub fn index_sources_for_run(&self, flag: Option<bool>) -> Vec<ocx_index::OcxIndex> {
        if self
            .index_check
            .bypass_warning_due(flag, &self.checked_index_sources, &self.refused_namespaces)
        {
            ocx_util::diagnostic_warn!("index catalog signature check skipped via --no-verify or OCX_NO_VERIFY");
        }
        self.index_check.resolved(&self.checked_index_sources, flag)
    }

    /// The refusing sources of the namespaces whose enforced index a registry mirror pulled off, for a
    /// command whose check `flag` resolves to running; the `index` verbs that pick a source per name need them.
    pub fn index_refusals_for_run(&self, flag: Option<bool>) -> Vec<ocx_index::Index> {
        self.index_check.refusing_sources(&self.refused_namespaces, flag)
    }

    /// The default-mode index, its sources checking their signed catalog as `flag` resolves it; warns on a bypass.
    ///
    /// Without `--remote` a listing reads the local index alone, so it skips no check and owes no warning.
    /// `resolves_manifests` says the command also resolves manifests, which asks a source on a local miss.
    pub fn default_index_for_run(&self, flag: Option<bool>, resolves_manifests: bool) -> ocx_index::Index {
        if (self.recorded_config.remote || resolves_manifests)
            && self
                .index_check
                .bypass_warning_due(flag, &self.checked_index_sources, &self.refused_namespaces)
        {
            ocx_util::diagnostic_warn!("index catalog signature check skipped via --no-verify or OCX_NO_VERIFY");
        }
        self.index_for(flag).unwrap_or_else(|| self.default_index.clone())
    }

    /// The index chain rebuilt over the sources `flag` resolves, or `None` when that equals the ambient one.
    fn index_for(&self, flag: Option<bool>) -> Option<ocx_index::Index> {
        if self.verify_enabled(flag) == self.verify_enabled(None) {
            return None;
        }
        let sources = self.index_check.resolved(&self.checked_index_sources, flag);
        let online_mode = Self::online_chain_mode(self.recorded_config.frozen, self.recorded_config.remote);
        let refusing = self.index_check.refusing_sources(&self.refused_namespaces, flag);
        let (mode, sources) = Self::chain_mode_and_sources(self.oci_index.as_ref(), &sources, refusing, online_mode);
        Some(
            ocx_index::Index::from_chained_with_content_store(
                self.local_index.clone(),
                sources,
                mode,
                self.file_structure.blobs.clone(),
            )
            .with_blob_lookup(self.blob_lookup.clone()),
        )
    }

    /// The manager whose index sources check their signed catalog as `flag` resolves it.
    ///
    /// The dropped check never touches the recorded expiry bound, and prints nothing of its own.
    pub fn manager_with_catalog_check(&self, flag: Option<bool>) -> ocx_package_manager::PackageManager {
        match self.index_for(flag) {
            Some(index) => self
                .manager
                .clone()
                .with_selected_index(index)
                // Replaced with the chain: the proof of origin reads the same sources.
                .with_index_sources(IndexSources {
                    sources: self.index_check.resolved(&self.checked_index_sources, flag),
                    ..self.manager.index_sources().clone()
                }),
            None => self.manager.clone(),
        }
    }

    /// Records why this version runs, for the programs it starts.
    pub fn with_chosen(mut self, chosen: Chosen) -> Self {
        self.chosen = chosen;
        self
    }

    /// Why this version runs the command.
    pub fn running(&self) -> &Running {
        &self.chosen.running
    }

    /// The version of the OCX the command line was typed to, when it handed over to this one.
    pub fn starter(&self) -> Option<&str> {
        self.chosen.starter.as_deref()
    }

    /// The installed OCX, spelled as the launcher pin spells a path.
    pub fn installed_ocx(&self) -> Option<&std::path::Path> {
        self.ocx_files.installed()
    }

    /// The arguments after the program name as typed, `--use-version` included.
    pub fn typed_arguments(&self) -> &[std::ffi::OsString] {
        &self.chosen.typed_arguments
    }

    /// What a child environment carries about the choice of ocx.
    pub(crate) fn child_ocx(&self) -> ChildOcx<'_> {
        self.ocx_files.child_ocx(&self.chosen.running)
    }

    /// The effective `[update]` posture: env ▸ local `config.toml` ▸ defaults, resolved once.
    pub fn update_policy(&self) -> &ocx_config::update::ResolvedUpdatePolicy {
        self.update_policy
            .get_or_init(|| ocx_config::update::ResolvedUpdatePolicy::resolve(self.config.update.as_ref()))
    }

    /// The execution state this process received, decoded once.
    pub fn inherited(&self) -> &Inherited {
        self.inherited.get_or_init(Inherited::from_process_env)
    }

    /// What this process writes into a child's policy for `mode`, computed once per mode.
    ///
    /// # Errors
    /// A `--config` the child's `OCX_CONFIG` list split would not return whole; the refusal is
    /// not cached, and recomputing it costs the same check.
    pub fn written_policy(&self, mode: WriteMode) -> Result<&PolicyLayer, ocx_config::error::Error> {
        let slot = match mode {
            WriteMode::Inherit => &self.written_policy[0],
            WriteMode::Clean => &self.written_policy[1],
        };
        if let Some(layer) = slot.get() {
            return Ok(layer);
        }
        let layer = self.with_policy_inputs(|inputs| inputs.to_write(mode))?;
        Ok(slot.get_or_init(|| layer))
    }

    /// What `ocx self update`'s hand-off child inherits: the received state and the policy this process writes.
    ///
    /// # Errors
    /// As [`Self::written_policy`].
    pub fn handoff_state(&self) -> Result<ocx_package_manager::HandoffState, ocx_config::error::Error> {
        Ok(ocx_package_manager::HandoffState {
            inherited: self.inherited().clone(),
            written: self.written_policy(WriteMode::Inherit)?.clone(),
        })
    }

    /// The `OCX_BINARY_PIN` value for this process's children, memoised at init.
    pub fn binary_pin(&self) -> Option<&std::path::Path> {
        self.binary_pin.as_deref()
    }

    /// The policy each seam reads where it reads the variable today, with the disagreements found.
    pub fn env_slot(&self) -> &(PolicyLayer, Vec<Disagreement>) {
        self.env_slot
            .get_or_init(|| self.with_policy_inputs(|inputs| inputs.env_slot()))
    }

    /// Builds the policy inputs from the typed flags, the received state and the explicitly set `OCX_*` values.
    fn with_policy_inputs<T>(&self, run: impl FnOnce(&PolicyInputs<'_>) -> T) -> T {
        // `--consent` / `--no-consent` are per-command and never reach the context.
        with_policy_inputs(&self.root_flags, false, self.inherited(), run)
    }

    /// The resolution policy an execution record states about this invocation.
    pub fn recorded_config(&self) -> &RecordedConfig {
        &self.recorded_config
    }

    /// The received `OCX_CONFIG` entries whose files had vanished and were therefore not loaded.
    pub fn skipped_received_config(&self) -> &[PathBuf] {
        &self.skipped_received_config
    }

    /// Whether tag resolution may only consult the local index (`--frozen` / `OCX_FROZEN`).
    pub fn frozen(&self) -> bool {
        self.recorded_config.frozen
    }

    /// Whether the ambient `OCX_NO_VERIFY` opt-out is in effect.
    pub fn no_verify(&self) -> bool {
        self.recorded_config.no_verify
    }

    /// Parallel-pull cap: `--jobs` ▸ `OCX_JOBS` ▸ unbounded.
    pub fn concurrency(&self) -> ocx_package_manager::Concurrency {
        self.concurrency
    }

    /// The fully merged config. Resolving `[managed]` from it skips the required-snapshot gate
    /// `try_init` enforces for ordinary commands.
    pub fn config(&self) -> &ocx_config::Config {
        &self.config
    }

    /// The discovered tiers alone, which a managed payload folds onto; with
    /// [`Self::config_overlay`] it lets `ocx config test` reproduce the adoption order.
    pub fn config_base(&self) -> &ocx_config::Config {
        &self.config_base
    }

    /// The explicit `OCX_CONFIG` / `--config` tier alone, which merges on top of a managed payload.
    pub fn config_overlay(&self) -> &ocx_config::Config {
        &self.config_overlay
    }

    /// The load every tier came from, so a reader of raw tiers never loads again and repeats its warnings.
    pub fn loaded_config(&self) -> &ocx_config::loader::LoadedConfig {
        &self.loaded_config
    }

    /// Loads the configuration again from the same inputs, so a chain a refresh just committed takes effect.
    ///
    /// The loader's discovery warnings were printed by the first load, so this one runs with logging off.
    pub async fn reload_config(&self) -> anyhow::Result<ocx_config::loader::LoadedConfig> {
        let replay = self.config_replay.clone();
        let project = self.project_path().map(Path::to_path_buf);
        let cwd = std::env::current_dir()?;
        let runtime = tokio::runtime::Handle::current();
        // The requires gate is a `dyn` without `Sync`, which a future held across an `.await` cannot carry, so
        // the load runs to completion on a blocking thread.
        let loaded = tokio::task::spawn_blocking(move || {
            runtime.block_on(async {
                let gate = OcxRequiresGate::new(super::version());
                let inputs = ConfigInputs {
                    explicit_path: replay.explicit_path.as_deref(),
                    explicit_project_path: project.as_deref(),
                    received_config_list: replay.received_list.as_deref(),
                    cwd: Some(&cwd),
                    requires_gate: &gate,
                };
                let quiet = log::max_level();
                log::set_max_level(log::LevelFilter::Off);
                let loaded = if replay.tolerate_retired_snapshot {
                    ConfigLoader::load_with_local_view_tolerating_retired_snapshot(inputs).await
                } else {
                    ConfigLoader::load_with_local_view(inputs).await
                };
                log::set_max_level(quiet);
                loaded
            })
        })
        .await
        .map_err(|join| anyhow::anyhow!("configuration reload task panicked: {join}"))??;
        Ok(loaded)
    }

    /// The locally-authored `[mirrors]` table, for re-asking [`is_published_namespace`] after init.
    pub fn local_mirrors(&self) -> Option<&std::collections::HashMap<String, ocx_config::mirror::MirrorConfig>> {
        self.local_mirrors.as_ref()
    }

    /// The effective `OCX_MANAGED_CONFIG`, gated by `OCX_NO_CONFIG`, with an empty value unset.
    pub fn managed_config_env_override(&self) -> Option<&str> {
        self.managed_config_env_override.as_deref()
    }

    /// The managed-config snapshot belonging to the current tier; `None` on an identity mismatch
    /// or any I/O or parse failure.
    pub fn managed_config_snapshot(&self) -> Option<&ocx_config::managed_config::ManagedConfigSnapshot> {
        self.managed_config_snapshot.as_ref()
    }

    /// The host-local view document verification reads (system, user, `$OCX_HOME` and explicit tiers).
    pub fn trust_inputs(&self) -> &ocx_package_manager::tasks::document_trust::TrustInputs {
        &self.trust_inputs
    }

    /// The patch world this invocation composes with, and the statements of the other world it ignored.
    pub fn patch_world(&self) -> &ocx_config::patch::PatchWorldDecision {
        &self.patch_world
    }

    /// Digest of the patch snapshot in force; `None` when `OCX_PATCH_SNAPSHOT` named nothing.
    pub fn patch_snapshot_digest(&self) -> Option<&ocx_oci::Digest> {
        self.patch_snapshot_digest.as_ref()
    }

    /// The registry client `ocx package verify` reads through, built on first call and present
    /// even under `--offline`.
    ///
    /// Offline blocks only the Sigstore trust services (check [`Self::is_offline`]); what
    /// [`Self::local_signature_clients`] cannot satisfy still comes from the registry.
    pub fn verify_client(&self) -> &ocx_oci::Client {
        self.registry_client_cell.get_or_init(|| self.client_builder().build())
    }

    /// What `ocx --offline package verify` asks before the registry, one place after the other, never a network; empty
    /// online. Not the cache: only an install may use what a cache lists.
    pub fn local_signature_clients(&self, registry: &str) -> Vec<ocx_oci::Client> {
        self.local_clients(registry, self.blob_lookup.signature_places(false))
    }

    /// What `ocx --offline package sbom` asks before the registry: every SBOM of the home and the blob directories at
    /// once; empty online.
    pub fn local_sbom_clients(&self, registry: &str) -> Vec<ocx_oci::Client> {
        self.local_clients(registry, vec![ocx_oci::client::Listing::HomeAndDirs])
    }

    fn local_clients(&self, registry: &str, listings: Vec<ocx_oci::client::Listing>) -> Vec<ocx_oci::Client> {
        use ocx_oci::referrer::media_types as types;

        if !self.offline {
            return Vec::new();
        }
        let accepted: Vec<String> = [
            types::SIGSTORE_BUNDLE_V03,
            types::COSIGN_SIG_ARTIFACT_TYPE,
            types::COSIGN_SBOM_ARTIFACT_TYPE,
            types::COSIGN_SBOM_SPDX_JSON,
            types::COSIGN_SBOM_CYCLONEDX_XML,
        ]
        .iter()
        .chain(types::SBOM_ARTIFACT_TYPES)
        .map(|&declared| declared.to_owned())
        .collect();
        listings
            .into_iter()
            .map(|listing| {
                self.verify_client().clone().with_local_listing(
                    listing,
                    self.file_structure.blobs.root().to_path_buf(),
                    self.blob_lookup.clone(),
                    registry,
                    accepted.clone(),
                )
            })
            .collect()
    }
}

/// One namespace's `[registries."<ns>"].trusted_hosts` SSRF exemption, or none.
///
/// Free so [`Context::build_index_sources`], which runs before a `Context` exists, reads it
/// the same way announce and claim do.
fn trusted_hosts_for(config: &ocx_config::Config, registry: &str) -> Vec<String> {
    config
        .registries
        .as_ref()
        .and_then(|registries| registries.get(registry))
        .and_then(|entry| entry.trusted_hosts.clone())
        .unwrap_or_default()
}

/// Every namespace's declared `trusted_hosts`, for the chained index.
///
/// Covers every namespace, not only index-bearing ones: a source-less namespace has nowhere
/// else to carry its exemption.
fn trusted_hosts_by_namespace(config: &ocx_config::Config) -> std::collections::HashMap<String, Vec<String>> {
    let Some(registries) = config.registries.as_ref() else {
        return std::collections::HashMap::new();
    };
    registries
        .iter()
        .filter_map(|(namespace, entry)| {
            let hosts = entry.trusted_hosts.clone()?;
            (!hosts.is_empty()).then(|| (namespace.clone(), hosts))
        })
        .collect()
}

/// Builds the client that fetches the managed-config payload, from the local-only tiers and
/// the raw environment only (`adr_managed_config_tier.md`, "Mirror posture"). The merged
/// config would let a snapshot declaring its own host `insecure` downgrade the next
/// snapshot's fetch to plaintext.
///
/// # Errors
///
/// [`ocx_config::mirror::MirrorConfigError`] when the local `[mirrors]` plus `OCX_MIRRORS` do
/// not resolve, including an `http://` mirror nothing here licenses.
fn build_managed_config_client(
    local_only_config: &ocx_config::Config,
    env_mirrors: Vec<(String, ocx_config::mirror::MirrorConfig)>,
    env_insecure_registries: &[String],
    progress: &ocx_console::progress::ProgressManager,
    extra_roots: &ExtraRoots,
) -> anyhow::Result<ocx_oci::Client> {
    let insecure_hosts = ocx_config::insecure::insecure_hosts(local_only_config, env_insecure_registries);
    let mirrors = ocx_config::mirror::resolve_mirror_map(local_only_config, env_mirrors, &insecure_hosts)
        .map_err(anyhow::Error::new)?;
    // `extra_roots` must be the caller's local view too.
    Ok(client_builder(
        &ocx_oci::MirrorMap::new(mirrors.registry),
        progress,
        &insecure_hosts,
        extra_roots,
    )
    .build())
}

/// The `[packages]` section as the package manager takes it.
fn package_protection(
    packages: Option<&ocx_config::packages::PackagesConfig>,
) -> ocx_package_manager::protection::PackageProtection {
    ocx_package_manager::protection::PackageProtection::new(
        packages.and_then(|packages| packages.read_only).unwrap_or(true),
        packages
            .and_then(|packages| packages.writable.clone())
            .unwrap_or_default(),
    )
}

/// Resolves the blob settings of this invocation into the one lookup every reader shares, and names the
/// cache directory a prune would work on.
///
/// # Errors
///
/// A missing `--blob-dir` (exit 79). A blob cache root that cannot be opened is one warning.
async fn build_blob_lookup(
    options: &ContextOptions,
    policy: &PolicyLayer,
    config: &ocx_config::Config,
    cwd: &Path,
    file_structure: &file_structure::FileStructure,
) -> anyhow::Result<(
    ocx_oci::blob_lookup::BlobLookup,
    Option<ocx_oci::blob_lookup::CacheLocation>,
)> {
    let settings = super::blob_settings::resolve(options, policy, config, cwd)?;
    let dirs: Vec<_> = settings.dirs.into_iter().map(|dir| dir.path).collect();
    let location = settings.cache_dir.map(|dir| ocx_oci::blob_lookup::CacheLocation {
        dir,
        home: file_structure.root().to_path_buf(),
        blob_dirs: dirs.clone(),
        read_only: settings.cache_read_only,
    });
    let cache = match location.clone() {
        Some(location) => ocx_oci::blob_lookup::BlobCacheDir::open(location, file_structure.locks.clone()).await,
        None => None,
    };
    Ok((ocx_oci::blob_lookup::BlobLookup::new(dirs, cache), location))
}

/// `client` reading `lookup` first and teeing network layer pulls into its cache; an empty lookup changes nothing.
fn with_blob_lookup(
    client: ocx_oci::Client,
    lookup: &std::sync::Arc<ocx_oci::blob_lookup::BlobLookup>,
) -> ocx_oci::Client {
    if lookup.is_empty() {
        return client;
    }
    let client = client.with_blob_lookup(lookup.clone());
    match lookup.cache() {
        Some(cache) => client.with_blob_cache(cache.clone()),
        None => client,
    }
}

/// The shared `ClientBuilder` recipe; [`Context::client_builder`] wraps it, and init-time
/// callers use it before a `Context` exists.
fn client_builder(
    mirror_map: &ocx_oci::MirrorMap,
    progress: &ocx_console::progress::ProgressManager,
    insecure_hosts: &[String],
    extra_roots: &ExtraRoots,
) -> ocx_oci::ClientBuilder {
    ocx_oci::ClientBuilder::new()
        .plain_http_registries(insecure_hosts.to_vec())
        .mirrors(mirror_map.clone())
        .progress(progress.clone())
        .extra_roots(extra_roots.clone())
}

/// The rule-set sources the system tier names, read off its own table: a repository there is locked against a
/// nearer tier and applies even to a package a project opted out.
fn system_rule_sources(tiers: &[ocx_config::loader::TierSource]) -> Vec<String> {
    let system = ocx_config::ConfigTier::System.to_string();
    tiers
        .iter()
        .filter(|tier| tier.from == system)
        .filter_map(|tier| tier.raw.get("patches")?.get("sources")?.as_array())
        .flatten()
        .filter_map(|source| source.as_str().map(str::to_owned))
        .collect()
}

/// The auto-verify input, built on every context whether or not an operator `[[trust.policy]]` exists.
///
/// Returns `AutoVerifyInput` rather than `AutoVerify` so tests can read the resolved
/// endpoint. Only operator `config.toml` policies gate it; the project pool stays empty.
fn build_auto_verify(
    operator_policies: Vec<ocx_trust::TrustPolicy>,
    config: ocx_config::Config,
    sigstore_trust: Option<ocx_trust::SigstoreInstances>,
    registry_client: &ocx_oci::Client,
    offline: bool,
    state: StateStore,
    user_opted_out: bool,
) -> anyhow::Result<ocx_package_manager::AutoVerifyInput> {
    // Auto-verify keys its trust-root cache by this URL, so a bad URL fails the run: falling
    // back to the default would cache a self-hosted root under the public-good key.
    let rekor = resolve_public_rekor(None, sigstore_trust.as_ref());
    let rekor_url = ocx_oci::endpoint::validate_sigstore_url(&rekor, "[sigstore] rekor_url")?;
    Ok(ocx_package_manager::AutoVerifyInput {
        operator_policies,
        // ponytail: project `ocx.toml` policies are not read on OCI-tier surfaces yet; wire them
        // here when that follow-up lands.
        project_policies: Vec::new(),
        config,
        registry_client: registry_client.clone(),
        rekor_url,
        offline,
        state,
        sigstore_trust,
        home_trusted_root: ocx_config::loader::ConfigLoader::home_sigstore_trusted_root_path(),
        user_opted_out,
    })
}

/// Every namespace [`is_published_namespace`] admits, without warning, so ownership holds
/// under `--offline` where no source is built.
fn index_namespaces(
    config: &ocx_config::Config,
    local_mirrors: Option<&std::collections::HashMap<String, ocx_config::mirror::MirrorConfig>>,
) -> std::collections::HashSet<String> {
    config
        .registries
        .iter()
        .flatten()
        .filter(|(namespace, entry)| {
            entry.index.as_deref().is_some_and(|index| !index.is_empty())
                && !index_suppressed_by_local_mirror(entry, namespace, local_mirrors)
        })
        .map(|(namespace, _)| namespace.clone())
        .collect()
}

/// The warning for a locally-authored registry-role `[mirrors]` entry that suppresses the compiled-in index.
fn mirror_suppression_warning(namespace: &str) -> String {
    // The key can come from the managed tier, so it is sanitized before reaching the terminal.
    let namespace = crate::api::data::sanitize_for_terminal(namespace);
    format!(
        "[mirrors.\"{namespace}\"] pins this namespace at a mirror, so the compiled-in index \
         default for it is suppressed; it resolves as a plain OCI registry through the mirror, \
         without the index's digest verification or yank gate, and its index catalog signature is not \
         checked. Declare [registries.\"{namespace}\"] index explicitly to keep the index path."
    )
}

/// Whether `namespace` resolves through the ocx-index protocol: `index` is non-empty (`""` is
/// the kill switch) and not a compiled-in default a locally-authored `[mirrors]` entry pins at
/// a registry.
///
/// Never the merged tier or `OCX_MIRRORS`, or a managed payload could revoke the verified
/// path fleet-wide. `ocx index regenerate` calls this without built sources, so restating only
/// the first condition there would mint a `c/index.json` the resolver treats as derived.
pub fn is_published_namespace(
    entry: &ocx_config::RegistryConfig,
    namespace: &str,
    local_mirrors: Option<&std::collections::HashMap<String, ocx_config::mirror::MirrorConfig>>,
) -> bool {
    if entry.index.as_deref().is_none_or(str::is_empty) {
        return false;
    }
    if index_suppressed_by_local_mirror(entry, namespace, local_mirrors) {
        ocx_util::diagnostic_warn!("{}", mirror_suppression_warning(namespace));
        return false;
    }
    true
}

/// Resolves `--jobs` ▸ `OCX_JOBS` ▸ unbounded; `0` means the logical-core count; an
/// invalid env value is refused at startup (exit 78).
fn resolve_concurrency(jobs: Option<usize>) -> ocx_package_manager::Concurrency {
    use std::num::NonZeroUsize;

    let raw = match jobs {
        Some(n) => Some(n),
        // `apply_env` already refused any set value that is not a non-negative integer.
        None => ocx_env::OCX_JOBS.get().and_then(|v| v.parse::<usize>().ok()),
    };

    match raw {
        None => ocx_package_manager::Concurrency::Unbounded,
        Some(0) => ocx_package_manager::Concurrency::cores(),
        Some(n) => ocx_package_manager::Concurrency::Limit(NonZeroUsize::new(n).expect("n > 0 covered above")),
    }
}

/// Refuse `--global` alongside an explicit `--project` / `OCX_PROJECT`.
///
/// clap rejects the flag pair; this closes the env-sourced gap (`OCX_PROJECT` is not a clap
/// arg). A CWD-discovered project is not explicit, so
/// `--global` inside a project tree is legal (`adr_global_toolchain_tier.md`).
///
/// # Errors
///
/// [`UsageError`](crate::error::UsageError) (exit `64`) on the conflict.
fn check_global_project_exclusivity(global: bool, project_flag: bool) -> Result<(), crate::error::UsageError> {
    // `OCX_PROJECT=""` means unset to the loader, so it is no explicit selection here.
    let explicit_project = project_flag || ocx_env::OCX_PROJECT.get().is_some();
    if global && explicit_project {
        return Err(crate::error::UsageError::new(
            "--global cannot be combined with an explicit --project / OCX_PROJECT selection",
        ));
    }
    Ok(())
}

/// Refuse `--frozen` alongside `--remote`, which contradict each other.
///
/// clap rejects the flag pair; this closes the env-sourced gap (`OCX_FROZEN` / `OCX_REMOTE`
/// via the arg defaults). `--frozen` + `--offline` stays allowed: offline wins.
///
/// # Errors
///
/// [`UsageError`](crate::error::UsageError) (exit `64`) when both are set.
fn check_frozen_remote_exclusivity(frozen: bool, remote: bool) -> Result<(), crate::error::UsageError> {
    if frozen && remote {
        return Err(crate::error::UsageError::new(
            super::context_options::FROZEN_REMOTE_REFUSAL,
        ));
    }
    Ok(())
}

/// Runs `run` over the policy inputs of one process: typed flags, the received state's layer
/// (the header alone when the payload is unreadable) and the explicitly set `OCX_*` values.
pub(super) fn with_policy_inputs<T>(
    flags: &RootFlags,
    no_consent_flag: bool,
    inherited: &Inherited,
    run: impl FnOnce(&PolicyInputs<'_>) -> T,
) -> T {
    let received = match inherited {
        Inherited::Absent => None,
        Inherited::Readable(state) => Some(PolicyLayer {
            narrowing: state.narrowing,
            home: state.home.clone(),
            policy: state.policy.clone(),
        }),
        header_only @ Inherited::Unreadable { .. } => Some(PolicyLayer {
            narrowing: header_only.narrowing(),
            home: header_only.home().map(Path::to_path_buf),
            policy: Default::default(),
        }),
    };
    let ambient = PolicyLayer::from_ambient();
    run(&PolicyInputs {
        flags,
        no_consent_flag,
        received: received.as_ref(),
        ambient: &ambient,
    })
}

/// A boolean setting at its env tier: an explicitly set variable reads as ever (an invalid value still
/// fails), otherwise the value the parent ocx passed down, otherwise off.
fn bool_or_received(var: &'static ocx_env::EnvVar, received: Option<bool>) -> Result<bool, ocx_env::InvalidEnv> {
    if var.get_os().is_some() {
        var.bool_or(false)
    } else {
        Ok(received.unwrap_or(false))
    }
}

/// `OCX_ALLOW_YANKED` at its env tier. Read from the received state directly, since the index-source
/// builder runs apart from `try_init`'s resolved slot.
fn allow_yanked_setting(inherited: &Inherited) -> Result<bool, ocx_env::InvalidEnv> {
    bool_or_received(
        &ocx_env::OCX_ALLOW_YANKED,
        received_policy(inherited).and_then(|policy| policy.allow_yanked),
    )
}

/// Install the policy a parent ocx passed down for the seams too far from `Context` to take it as a parameter.
///
/// Every path that reads the loader or the project walk calls this first, `Context`-free ones included
/// (the hook, the shell start, completion); the first call wins. Process-global, so it does nothing under
/// the seam and never in a unit-test binary, where tests craft states of their own.
#[cfg_attr(test, allow(unused_variables))]
pub(crate) fn install_received_policy(inherited: &Inherited) {
    #[cfg(not(test))]
    if !super::in_seam()
        && let Some(policy) = received_policy(inherited)
    {
        ocx_config::exec_state::received::install(policy.clone());
    }
}

/// The policy a parent ocx passed down; none when the state is absent or its payload unreadable.
pub(super) fn received_policy(inherited: &Inherited) -> Option<&ocx_config::exec_state::Policy> {
    match inherited {
        Inherited::Readable(state) => Some(&state.policy),
        Inherited::Absent | Inherited::Unreadable { .. } => None,
    }
}

/// What the three seams that read an `OCX_*` list or directory today take as their env tier.
struct SlotSeams {
    insecure: Vec<String>,
    mirrors: Vec<(String, ocx_config::mirror::MirrorConfig)>,
    records_env: ocx_package_manager::record::RecordsOptions,
}

/// The env tier of the insecure-host, mirror and records seams from the resolved env slot.
///
/// The slot already holds the ambient variable where it is set and the received value otherwise, so a
/// received value reaches a seam only as an env-tier entry: the seam's own SYSTEM locks clamp it.
fn slot_seams(slot: &PolicyLayer) -> Result<SlotSeams, ocx_config::mirror::MirrorConfigError> {
    Ok(SlotSeams {
        insecure: ocx_config::insecure::parse_host_list(slot.policy.insecure_registries.as_deref()),
        mirrors: ocx_config::mirror::parse_env_mirrors(slot.policy.mirrors.as_deref())?,
        records_env: ocx_package_manager::record::RecordsOptions::from_values(
            slot.policy.records_dir.clone(),
            slot.policy.records_name.clone(),
        ),
    })
}

/// The `set_helper_env` pairs of a credential helper: a fixed state (header `2;n=credential_helper`
/// plus the resolved home, so a helper that calls ocx finds the same one; default payload) and the memoised pin. They override the ambient
/// values the helper would otherwise inherit.
fn helper_env_pairs(home: Option<PathBuf>, pin: Option<&Path>) -> Vec<(String, String)> {
    let state = ExecState {
        home,
        narrowing: Narrowing {
            credential_helper: true,
            ..Narrowing::default()
        },
        ..ExecState::default()
    };
    let name = |var: &'static ocx_env::EnvVar| var.declaration().name.to_owned();
    let mut pairs = Vec::new();
    if let Some(value) = ocx_config::exec_state::encode(&state).value {
        pairs.push((name(&ocx_env::__OCX_ENV_STATE), value));
    }
    // The pair is always written: `set_helper_env` can only add to what the helper inherits, and an
    // empty pin reads as unset, so an ambient pin never reaches it.
    let pin = pin.map(|pin| pin.to_string_lossy().into_owned()).unwrap_or_default();
    pairs.push((name(&ocx_env::OCX_BINARY_PIN), pin));
    pairs
}

/// The one-line stderr warnings the received state earns: an unreadable state (the warning's one
/// `Display`, also what a spawn site prints), and each relaxing field an explicit variable overrode.
/// Fields are named, values never printed.
fn state_notices(inherited: &Inherited, disagreements: &[Disagreement]) -> Vec<String> {
    let mut lines = Vec::new();
    if let Inherited::Unreadable { header, reason } = inherited {
        lines.push(unreadable_notice(header.major, *reason));
    }
    for disagreement in disagreements {
        lines.push(format!(
            "ocx: {} is set and differs from the value the parent ocx passed down in its environment state; the variable wins",
            field_variable(disagreement.field)
        ));
    }
    lines
}

/// The one process-wide record that the unreadable-state warning went out, so a command that reads the
/// state at init and again at a spawn says it once.
static UNREADABLE_NOTICED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The unreadable-state warning line, the single wording shared by init and every spawn site.
fn unreadable_notice(received_major: Option<u32>, reason: UnreadableReason) -> String {
    format!(
        "ocx: {}",
        ProjectionWarning::InheritedUnreadable { received_major, reason }
    )
}

/// The stderr lines a projection's warnings earn, each the warning's one `Display` behind `ocx: `.
pub(crate) fn projection_notices(warnings: &[ProjectionWarning]) -> Vec<String> {
    warnings.iter().map(|warning| format!("ocx: {warning}")).collect()
}

/// Prints [`projection_notices`] to stderr, the one place a spawn site reports its projection warnings.
/// The unreadable-state warning prints once per process, whether init or the spawn gets there first.
pub(crate) fn report_projection_warnings(warnings: &[ProjectionWarning]) {
    for (warning, line) in warnings.iter().zip(projection_notices(warnings)) {
        if matches!(warning, ProjectionWarning::InheritedUnreadable { .. })
            && UNREADABLE_NOTICED.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            continue;
        }
        eprintln!("{line}");
    }
}

/// The environment variable a policy field is the received copy of.
fn field_variable(field: &str) -> String {
    match field {
        "config_path" => "OCX_CONFIG".to_owned(),
        "index_dir" => "OCX_INDEX".to_owned(),
        "patch_snapshot_path" => "OCX_PATCH_SNAPSHOT".to_owned(),
        "insecure_registries" => "OCX_INSECURE_REGISTRIES".to_owned(),
        other => format!("OCX_{}", other.to_ascii_uppercase()),
    }
}

/// One warning per in-window retired spelling that is set, from one scan of the environment.
///
/// # Errors
///
/// [`RetiredEnvError`](crate::error::RetiredEnvError) (exit `78`) when a removed spelling is set;
/// an inverted one is always removed, or an old setting would flip a hardening switch.
fn retired_env_notices() -> Result<Vec<String>, crate::error::RetiredEnvError> {
    use ocx_env::{Change, Status};

    let (mut refused, mut notices) = (Vec::new(), Vec::new());
    for entry in ocx_env::retired_hits(&ocx_env::snapshot()) {
        let (name, replacement) = (entry.name, entry.replacement.name());
        match (entry.change, entry.status) {
            // Never honoured and never fatal: the notice is the whole effect, and a removed row is inert.
            (Change::Withdrawn, Status::Window { removal }) => {
                notices.push(format!(
                    "{name} is no longer read; pass {replacement} instead (the variable is removed in {removal})"
                ));
            }
            (Change::Withdrawn, Status::Removed) => {}
            (Change::Polarity, _) | (_, Status::Removed) => refused.push(entry),
            (Change::Rename, Status::Window { removal }) => {
                notices.push(format!(
                    "{name} is renamed to {replacement}; the old name is removed in {removal}"
                ));
            }
            (Change::ValueRename { old, new }, Status::Window { removal }) => {
                notices.push(format!(
                    "{name}={old} is renamed to {name}={new}; the old value is removed in {removal}"
                ));
            }
        }
    }
    if refused.is_empty() {
        Ok(notices)
    } else {
        Err(crate::error::RetiredEnvError { refused })
    }
}

/// One warning per non-hardening boolean set to a value that is not a boolean, which reads as its
/// default. Names the key only: the value may be a secret pasted into the wrong variable.
fn invalid_boolean_env_notices() -> Vec<String> {
    ocx_env::all()
        .filter(|var| var.on_invalid == ocx_env::OnInvalid::Default && var.value == ocx_env::EnvValue::Bool)
        // Set, yet answering whichever default it is asked for: only an unparseable value does that.
        .filter(|var| var.get_os().is_some() && var.bool_or(false).ok() != var.bool_or(true).ok())
        .map(|var| {
            format!(
                "environment variable '{}' has an invalid value and is ignored",
                var.name
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! Spec for the `--global` ⟂ explicit-project exclusivity guard.
    //!
    //! `--global` is a single root-level flag (peer of `--project`); the
    //! `--global` + `--project` *flag* pair is rejected by clap
    //! (`conflicts_with`). [`check_global_project_exclusivity`] closes the
    //! env-sourced gap clap cannot see (`OCX_PROJECT` is not a clap arg). That gap is
    //! exercised end-to-end by `test/tests/test_global_toolchain.py`
    //! (`test_env_global_with_env_project_conflict`). This test pins the
    //! `--project`-flag path, whose `||` short-circuits before any env read
    //! and is therefore deterministic.
    use super::*;
    use ocx_config::exec_state::UnreadableReason;
    use ocx_exit::ClassifyExitCode;
    use ocx_exit::ExitCode;

    #[test]
    fn only_not_found_counts_as_a_missing_received_config() {
        use std::io::{Error, ErrorKind};
        assert!(is_not_found(Err(Error::from(ErrorKind::NotFound))));
        assert!(!is_not_found(Err(Error::from(ErrorKind::PermissionDenied))));
        assert!(!is_not_found(Ok(())));
    }

    // ── the env slot feeding the three seams ──

    fn received_with(policy: ocx_config::exec_state::Policy) -> PolicyLayer {
        PolicyLayer {
            policy,
            ..PolicyLayer::default()
        }
    }

    /// The env slot of one process: no flags, the given received layer and the given ambient layer.
    fn slot_of(received: &PolicyLayer, ambient: &PolicyLayer) -> (PolicyLayer, Vec<Disagreement>) {
        PolicyInputs {
            flags: &RootFlags::default(),
            no_consent_flag: false,
            received: Some(received),
            ambient,
        }
        .env_slot()
    }

    fn system_registry(host: &str, insecure: bool) -> ocx_config::Config {
        let mut entry = ocx_config::registry::RegistryConfig {
            insecure: Some(insecure),
            ..Default::default()
        };
        entry.lock_as_system();
        ocx_config::Config {
            registries: Some([(host.to_owned(), entry)].into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_system_insecure_false_clamps_a_received_host_list_naming_the_host() {
        let received = received_with(ocx_config::exec_state::Policy {
            insecure_registries: Some("locked.corp:5000,open.corp".into()),
            ..Default::default()
        });
        let (slot, disagreements) = slot_of(&received, &PolicyLayer::default());
        assert!(disagreements.is_empty());
        let seams = slot_seams(&slot).expect("a plain host list parses");
        let hosts = ocx_config::insecure::insecure_hosts(&system_registry("locked.corp:5000", false), &seams.insecure);
        assert_eq!(hosts, vec!["open.corp".to_owned()]);
    }

    #[test]
    fn a_locked_records_dir_clamps_a_received_records_dir() {
        let received = received_with(ocx_config::exec_state::Policy {
            records_dir: Some("/tmp/received".into()),
            ..Default::default()
        });
        let (slot, _) = slot_of(&received, &PolicyLayer::default());
        let seams = slot_seams(&slot).expect("records parse");
        assert_eq!(seams.records_env.dir.as_deref(), Some(Path::new("/tmp/received")));

        let mut system = ocx_package_manager::record::RecordsOptions {
            dir: Some("/var/log/ocx".into()),
            ..Default::default()
        };
        system.lock_as_system();
        system.merge(seams.records_env);
        assert_eq!(system.dir.as_deref(), Some(Path::new("/var/log/ocx")));
    }

    #[test]
    fn received_mirrors_enter_only_when_the_ambient_variable_is_unset() {
        let received = received_with(ocx_config::exec_state::Policy {
            mirrors: Some(r#"{"ghcr.io":"https://received.corp"}"#.into()),
            ..Default::default()
        });
        let entries = |ambient: &PolicyLayer| {
            let (slot, _) = slot_of(&received, ambient);
            slot_seams(&slot).expect("mirrors parse").mirrors
        };
        assert_eq!(
            entries(&PolicyLayer::default())[0].1.registry.as_deref(),
            Some("https://received.corp")
        );

        let ambient = received_with(ocx_config::exec_state::Policy {
            mirrors: Some(r#"{"ghcr.io":"https://ambient.corp"}"#.into()),
            ..Default::default()
        });
        let winning = entries(&ambient);
        assert_eq!(winning.len(), 1);
        assert_eq!(winning[0].1.registry.as_deref(), Some("https://ambient.corp"));
    }

    #[test]
    fn a_disagreement_is_one_line_naming_the_variable_and_never_its_value() {
        let received = received_with(ocx_config::exec_state::Policy {
            index_dir: Some("/received-index".into()),
            ..Default::default()
        });
        let ambient = received_with(ocx_config::exec_state::Policy {
            index_dir: Some("/ambient-index".into()),
            ..Default::default()
        });
        let (slot, disagreements) = slot_of(&received, &ambient);
        assert_eq!(slot.policy.index_dir.as_deref(), Some(Path::new("/ambient-index")));
        let lines = state_notices(&Inherited::Absent, &disagreements);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("ocx: OCX_INDEX "), "{lines:?}");
        assert!(!lines[0].contains("index-dir") && !lines[0].contains("/received-index"));
    }

    #[test]
    fn an_unreadable_state_earns_one_state_line() {
        let inherited = Inherited::Unreadable {
            header: Default::default(),
            reason: UnreadableReason::OtherMajor,
        };
        let lines = state_notices(&inherited, &[]);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("ocx:") && lines[0].to_lowercase().contains("state"));
        assert!(state_notices(&Inherited::Absent, &[]).is_empty());
    }

    #[test]
    fn projection_warnings_print_as_one_ocx_line_through_their_display() {
        let warnings = [
            ProjectionWarning::InheritedUnreadable {
                received_major: None,
                reason: UnreadableReason::HeaderInvalid,
            },
            ProjectionWarning::CannotIsolate,
        ];
        let all = projection_notices(&warnings);
        assert_eq!(all.len(), 2, "{all:?}");
        for (line, warning) in all.iter().zip(&warnings) {
            assert_eq!(line, &format!("ocx: {warning}"));
        }
    }

    /// Init and a spawn site word the unreadable state identically: both are the warning's `Display`.
    #[test]
    fn the_unreadable_state_has_one_wording_at_init_and_at_the_spawn() {
        for major in [None, Some(9)] {
            let inherited = Inherited::Unreadable {
                header: ocx_config::exec_state::HeaderView {
                    major,
                    ..Default::default()
                },
                reason: UnreadableReason::OtherMajor,
            };
            let init = state_notices(&inherited, &[]);
            let spawn = projection_notices(&[ProjectionWarning::InheritedUnreadable {
                received_major: major,
                reason: UnreadableReason::OtherMajor,
            }]);
            assert_eq!(init, spawn);
            assert!(init[0].ends_with("unset __OCX_ENV_STATE to drop it"), "{init:?}");
        }
    }

    #[test]
    fn every_policy_field_names_an_ocx_variable() {
        for (field, _) in ocx_config::exec_state::policy::field_classes() {
            let name = field_variable(field);
            assert!(
                name.starts_with("OCX_") && name == name.to_ascii_uppercase(),
                "{field} -> {name}"
            );
        }
        assert_eq!(field_variable("config_path"), "OCX_CONFIG");
        assert_eq!(field_variable("no_verify"), "OCX_NO_VERIFY");
    }

    #[test]
    fn the_credential_helper_state_is_fixed_and_carries_the_pin() {
        let home = std::env::temp_dir().join("ocx-home");
        let pairs = helper_env_pairs(Some(home.clone()), Some(Path::new("/pinned/ocx")));
        let get = |var: &'static ocx_env::EnvVar| {
            pairs
                .iter()
                .find(|(key, _)| key == var.declaration().name)
                .map(|(_, value)| value.as_str())
        };
        let state = get(&ocx_env::__OCX_ENV_STATE).expect("state pair");
        let (header, _payload) = state.split_once('.').expect("a header ends at the first dot");
        assert!(
            header.starts_with("2;n=credential_helper;h="),
            "the helper narrowing and the home, no other name: {header}"
        );
        // The payload is the default state: nothing the ambient state carried survives into the helper.
        let Inherited::Readable(decoded) = ocx_config::exec_state::decode(Some(std::ffi::OsStr::new(state))) else {
            panic!("the helper state must decode as readable");
        };
        assert_eq!(decoded.home.as_ref(), Some(&home));
        assert_eq!(decoded.policy, ocx_config::exec_state::Policy::default());
        assert!(decoded.applied.is_empty(), "no applied records");
        assert_eq!(
            decoded,
            ExecState {
                narrowing: Narrowing {
                    credential_helper: true,
                    ..Narrowing::default()
                },
                home: Some(home),
                ..ExecState::default()
            }
        );
        assert_eq!(get(&ocx_env::OCX_BINARY_PIN), Some("/pinned/ocx"));
        assert_eq!(pairs.len(), 2);
    }

    /// With no pin the pair is still written, empty: `set_helper_env` can only add to the inherited
    /// environment, and an empty `OCX_BINARY_PIN` reads as unset where ocx reads it, so an ambient pin
    /// never reaches the helper.
    #[test]
    fn without_a_pin_the_helper_environment_blanks_an_ambient_pin() {
        let pairs = helper_env_pairs(None, None);
        let pin: Vec<_> = pairs
            .iter()
            .filter(|(key, _)| key == ocx_env::OCX_BINARY_PIN.declaration().name)
            .collect();
        assert_eq!(pin.len(), 1, "the pin pair is always written: {pairs:?}");
        assert_eq!(
            pin[0].1, "",
            "an empty value overrides whatever the helper would inherit"
        );
    }

    /// One `[[trust.policy]]`, enough to make `build_auto_verify` return
    /// `Some` — every field is optional at the serde layer.
    fn one_policy() -> Vec<ocx_trust::TrustPolicy> {
        vec![serde_json::from_str("{}").expect("an all-default trust policy parses")]
    }

    /// Call `build_auto_verify` with `sigstore` as the only varying input.
    fn auto_verify_input(
        sigstore: Option<ocx_trust::SigstoreInstances>,
    ) -> anyhow::Result<ocx_package_manager::AutoVerifyInput> {
        build_auto_verify(
            one_policy(),
            ocx_config::Config::default(),
            sigstore,
            &ocx_oci::ClientBuilder::new().build(),
            false,
            StateStore::new("/state"),
            false,
        )
    }

    /// with no operator policy the input is still built, so an index-declared publisher can cover the package.
    #[test]
    fn auto_verify_is_built_with_no_operator_policy() {
        let input = build_auto_verify(
            Vec::new(),
            ocx_config::Config::default(),
            None,
            &ocx_oci::ClientBuilder::new().build(),
            false,
            StateStore::new("/state"),
            false,
        )
        .expect("no policy is not an error");
        assert!(input.operator_policies.is_empty());
    }

    /// Install and pull carry no `--rekor-url`, so the configured Rekor URL
    /// is the only tier between auto-verify and the builtin default. It used to
    /// read neither: the endpoint was hardcoded.
    ///
    /// The cache-key half is the part that bites. Auto-verify keys its
    /// trust-root cache by the Rekor instance, so an operator on a self-hosted
    /// stack was caching their private root under the public-good key.
    #[test]
    fn auto_verify_takes_its_rekor_endpoint_from_the_sigstore_config() {
        use ocx_sign::verify::trust_cache::cache_key_for_rekor;

        let configured = ocx_trust::SigstoreInstances::with_public(ocx_trust::SigstoreInstance {
            rekor_url: Some("https://rekor.corp.example".to_string()),
            ..Default::default()
        });
        let from_config = auto_verify_input(Some(configured)).expect("a valid config URL must not fail the run");
        let from_builtin = auto_verify_input(None).expect("the builtin default is valid");

        assert_eq!(
            from_config.rekor_url.host_str(),
            Some("rekor.corp.example"),
            "config must supply the Rekor endpoint"
        );
        assert_eq!(
            from_builtin.rekor_url.as_str().trim_end_matches('/'),
            ocx_oci::endpoint::DEFAULT_REKOR_URL,
            "with no config, the builtin default still applies"
        );
        assert_ne!(
            cache_key_for_rekor(&from_config.rekor_url),
            cache_key_for_rekor(&from_builtin.rekor_url),
            "the trust-root cache key must follow the endpoint, or a private root \
             is cached under the public-good key"
        );
    }

    /// A typo in the configured Rekor URL must fail the run: not panic (the
    /// endpoint used to be a compile-time constant and was `.expect()`ed), and
    /// not silently fall back to the public good, which would downgrade an
    /// operator's trust configuration without saying so.
    #[test]
    fn a_rejected_sigstore_rekor_url_fails_the_run_rather_than_falling_back() {
        let hostile = ocx_trust::SigstoreInstances::with_public(ocx_trust::SigstoreInstance {
            // Plain http off loopback: refused by the same SSRF guard the flag
            // tier hits.
            rekor_url: Some("http://rekor.corp.example".to_string()),
            ..Default::default()
        });
        let Err(err) = auto_verify_input(Some(hostile)) else {
            panic!("a rejected Rekor URL must fail the run");
        };
        assert_eq!(
            crate::exit::classify_error(err.as_ref()),
            ExitCode::UsageError,
            "a rejected endpoint URL exits 64 whichever tier supplied it"
        );
    }

    #[test]
    fn global_with_explicit_project_flag_is_usage_error() {
        let err = check_global_project_exclusivity(true, true)
            .expect_err("--global + explicit --project must be rejected (ADR §Decision 2)");
        assert_eq!(
            err.classify(),
            Some(ExitCode::UsageError),
            "the conflict must classify to ExitCode::UsageError (64)"
        );
        assert_eq!(
            ExitCode::UsageError as u8,
            64,
            "UsageError must be sysexits EX_USAGE (64)"
        );
        assert!(
            err.to_string().contains("--global"),
            "conflict message must name --global so users can grep stderr; got: {err}"
        );
    }

    #[test]
    fn frozen_with_remote_is_usage_error() {
        // clap rejects the `--frozen` + `--remote` flag pair; this guard closes
        // the env-sourced gap (OCX_FROZEN + OCX_REMOTE both via the arg
        // defaults). The conflict must classify to UsageError (64).
        let err = check_frozen_remote_exclusivity(true, true).expect_err("--frozen + --remote must be rejected");
        assert_eq!(
            err.classify(),
            Some(ExitCode::UsageError),
            "the conflict must classify to ExitCode::UsageError (64)"
        );
        assert!(
            err.to_string().contains("--frozen"),
            "conflict message must name --frozen so users can grep stderr; got: {err}"
        );
    }

    #[test]
    fn frozen_without_remote_is_ok() {
        // Frozen alone (and frozen+offline, which collapses to offline upstream)
        // is a valid combination — the guard only rejects frozen+remote.
        assert!(
            check_frozen_remote_exclusivity(true, false).is_ok(),
            "--frozen without --remote must be accepted"
        );
    }

    // ── `registries."<ns>".index` presence gates `OcxIndex` construction,
    //    per NAMESPACE (`adr_index_indirection.md`) ─────────────────────────
    //
    // `build_index_sources` constructs one `OcxIndex` per merged
    // `[registries."<ns>"]` entry that carries a non-empty `index` field —
    // NOT just `ocx.sh` (the earlier hard-coding). A namespace configured as
    // index-kind resolves through its own two-hop source; a namespace with no
    // `index` field gets no source and `chain_mode_and_sources` chains the
    // registry alone for it, so an outage on an unconfigured index endpoint
    // can never hard-block a plain-OCI namespace.

    /// Builds a `Config` with the given `(namespace, index)` registry
    /// entries.
    fn config_with_registries(entries: &[(&str, Option<&str>)]) -> ocx_config::Config {
        let mut registries = std::collections::HashMap::new();
        for (namespace, index) in entries {
            registries.insert(
                namespace.to_string(),
                ocx_config::RegistryConfig {
                    index: index.map(str::to_string),
                    ..Default::default()
                },
            );
        }
        ocx_config::Config {
            registries: Some(registries),
            ..Default::default()
        }
    }

    fn source_namespaces(sources: &[ocx_index::OcxIndex]) -> Vec<String> {
        sources.iter().map(|source| source.namespace().to_string()).collect()
    }

    /// A builder that reads `OCX_ALLOW_YANKED` must wait for a test that holds the environment lock with an invalid value.
    #[test]
    fn building_index_sources_waits_for_the_environment_lock() {
        use std::sync::mpsc;
        use std::time::Duration;

        let (locked_tx, locked_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let setter = std::thread::spawn(move || {
            let env = ocx_env::overrides::lock();
            env.set(&ocx_env::OCX_ALLOW_YANKED, "SECRET");
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
        });
        locked_rx.recv().unwrap();

        let (builder_tx, builder_rx) = mpsc::channel();
        let builder = std::thread::spawn(move || {
            let config = config_with_registries(&[("corp.example", Some("https://index.corp.example"))]);
            let built = build_test_sources(true, &config, &std::collections::BTreeMap::new());
            builder_tx.send(built.is_ok()).unwrap();
        });

        assert_eq!(
            builder_rx.recv_timeout(Duration::from_millis(200)),
            Err(mpsc::RecvTimeoutError::Timeout),
            "the builder answered while another test held the lock with an invalid value"
        );
        release_tx.send(()).unwrap();
        setter.join().unwrap();
        assert!(
            builder_rx.recv().unwrap(),
            "after the release the variable is unset and the build succeeds"
        );
        builder.join().unwrap();
    }

    /// Calls [`Context::build_index_sources`] with the physical-client inputs the
    /// wiring tests don't vary (an empty registry mirror map, no plain-HTTP hosts,
    /// disabled progress). `online` and the two config maps are what these tests
    /// exercise. Takes the environment lock: no caller may hold it.
    fn build_test_sources(
        online: bool,
        config: &ocx_config::Config,
        mirrors_index: &std::collections::BTreeMap<String, ocx_oci::client::mirror_map::ParsedMirror>,
    ) -> anyhow::Result<Vec<ocx_index::OcxIndex>> {
        let _env = ocx_env::overrides::lock();
        Context::build_index_sources(
            online,
            config,
            None,
            mirrors_index,
            &ocx_oci::MirrorMap::default(),
            &[],
            &ocx_console::progress::ProgressManager::disabled(),
            &ExtraRoots::default(),
            &test_index_check(false),
        )
    }

    const GOLDEN_KEY: &[u8] = include_bytes!("../../../../test/tests/fixtures/golden/keys/cosign.key");
    const GOLDEN_PUBLIC_KEY: &str = include_str!("../../../../test/tests/fixtures/golden/keys/cosign.pub");
    /// A well-formed key that signed nothing here.
    const UNLISTED_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----\nMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEHKf0zqUEudwCix/9rS4Fn7nEjpG3\nIJt/JQukjC1J2EuX6CcB6cX/2wtIoc1arumQbrlNjFWMT6QAz3SEHOOcjA==\n-----END PUBLIC KEY-----\n";
    const WIRED_NAMESPACE: &str = "idx.example";

    /// A one-shot-per-connection HTTP/1.1 server over a fixed route table; every other path is a 404.
    async fn serve_routes(routes: std::collections::HashMap<&'static str, Vec<u8>>) -> std::net::SocketAddr {
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binds a port");
        let address = listener.local_addr().expect("a bound address");
        let routes = std::sync::Arc::new(routes);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let routes = routes.clone();
                tokio::spawn(async move {
                    let (read, mut write) = socket.into_split();
                    let mut reader = tokio::io::BufReader::new(read);
                    let mut request_line = String::new();
                    if reader.read_line(&mut request_line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    loop {
                        let mut header = String::new();
                        match reader.read_line(&mut header).await {
                            Ok(0) | Err(_) => return,
                            Ok(_) if header.trim_end().is_empty() => break,
                            Ok(_) => {}
                        }
                    }
                    let target = request_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    let (status, body) = match routes.get(target.as_str()) {
                        Some(body) => ("200 OK", body.as_slice()),
                        None => ("404 Not Found", &b""[..]),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\ncontent-length: {}\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = write.write_all(head.as_bytes()).await;
                    let _ = write.write_all(body).await;
                    let _ = write.shutdown().await;
                });
            }
        });
        address
    }

    /// The golden key's DSSE bundle over `catalog`, as `ocx index sign --key` writes it.
    async fn sign_fixture_catalog(catalog: &[u8]) -> Vec<u8> {
        use ocx_sign::detached::{INDEX_CATALOG_PREDICATE_TYPE, SigningEndpoints, sign_statement};
        use ocx_sign::sign::key_backend::PemKeyBackend;
        use ocx_sign::sign::key_signer::KeySigner;

        let backend =
            PemKeyBackend::from_encrypted_pem(GOLDEN_KEY, b"ocxtest", ocx_trust::key_ref::KeyBackendKind::File)
                .expect("the golden key decrypts");
        let signer = KeySigner::new(std::sync::Arc::new(backend), None);
        let (fulcio, rekor) = (
            ocx_oci::endpoint::validate_sigstore_url("https://fulcio.example", "fulcio").expect("a url"),
            ocx_oci::endpoint::validate_sigstore_url("https://rekor.example", "rekor").expect("a url"),
        );
        let endpoints = SigningEndpoints {
            fulcio_url: &fulcio,
            rekor_url: &rekor,
            token: None,
            trusted_hosts: &[],
        };
        sign_statement(
            catalog,
            "c/index.json",
            INDEX_CATALOG_PREDICATE_TYPE,
            &serde_json::json!({ "registry": WIRED_NAMESPACE }),
            &signer,
            &endpoints,
        )
        .await
        .expect("a key signer signs")
        .bundle
    }

    /// Builds the one index source for a served, signed catalog through the production wiring and reads its catalog.
    /// Takes the environment lock around the synchronous wiring only: no caller may hold it.
    async fn fetch_wired_catalog(
        publisher_pem: &str,
        state: &Path,
    ) -> (
        ocx_index::error::Result<ocx_index::CatalogIndex>,
        ocx_package_manager::AutoVerifyInput,
    ) {
        let expires = (chrono::Utc::now() + chrono::Duration::days(30)).format("%Y-%m-%dT%H:%M:%SZ");
        let catalog = format!(r#"{{"format_version":1,"packages":{{}},"expires_at":"{expires}"}}"#).into_bytes();
        let signature = sign_fixture_catalog(&catalog).await;
        let address = serve_routes(std::collections::HashMap::from([
            ("/config.json", br#"{"format_version":1}"#.to_vec()),
            ("/c/index.json", catalog),
            ("/c/index.json.sigstore.json", signature),
        ]))
        .await;

        let entry: ocx_config::RegistryConfig = toml::from_str(&format!(
            "index = \"http://{address}\"\ntrusted_hosts = [\"127.0.0.1\"]\nindex_signature = \"enforce\"\n\
             index_publishers = [{{ kind = \"key\", key_pem = {} }}]\n",
            serde_json::to_string(publisher_pem).expect("a string serialises")
        ))
        .expect("the registry table parses");
        let config = ocx_config::Config {
            registries: Some(std::collections::HashMap::from([(WIRED_NAMESPACE.to_owned(), entry)])),
            ..Default::default()
        };
        let instances = ocx_trust::SigstoreInstances::default();
        let state = StateStore::new(state);
        // The wiring reads process environment variables; the guard must end before the fetch awaits.
        let env = ocx_env::overrides::lock();
        let index_check =
            IndexCheckPosture::new(false, Some(instances.clone()), state.clone()).expect("default rekor url is valid");
        let sources = Context::build_index_sources(
            true,
            &config,
            None,
            &std::collections::BTreeMap::new(),
            &ocx_oci::MirrorMap::default(),
            &[address.to_string()],
            &ocx_console::progress::ProgressManager::disabled(),
            &ExtraRoots::default(),
            &index_check,
        )
        .expect("the sources build");
        let [source] = sources.as_slice() else {
            panic!("one index-bearing namespace builds one source, got {}", sources.len());
        };
        let auto_verify = build_auto_verify(
            Vec::new(),
            config,
            Some(instances),
            &ocx_oci::ClientBuilder::new().build(),
            false,
            state,
            false,
        )
        .expect("auto-verify builds from the same instances");
        drop(env);
        (source.fetch_catalog_strict().await, auto_verify)
    }

    /// The real `IndexTrust` sits behind the wiring: a catalog the listed key signed is read.
    #[tokio::test]
    async fn the_wired_check_accepts_a_catalog_signed_by_a_listed_key() {
        let state = tempfile::tempdir().expect("a state dir");

        let (catalog, auto_verify) = fetch_wired_catalog(GOLDEN_PUBLIC_KEY, state.path()).await;

        catalog.expect("a listed key's catalog verifies under enforce");
        assert!(
            auto_verify.sigstore_trust.is_some(),
            "auto-verify is built from the instances the index check uses"
        );
    }

    /// And the same catalog under a signer list that does not name its key is refused, not read.
    #[tokio::test]
    async fn the_wired_check_refuses_a_catalog_signed_by_an_unlisted_key_under_enforce() {
        let state = tempfile::tempdir().expect("a state dir");

        let (catalog, _) = fetch_wired_catalog(UNLISTED_PUBLIC_KEY, state.path()).await;

        let error = catalog.expect_err("an unlisted key's catalog is refused under enforce");
        assert!(
            matches!(
                ocx_index::error::coalesced_cause(&error),
                ocx_index::error::Error::Trust(ocx_index::trust_error::IndexTrustError::SignatureInvalid { .. })
            ),
            "refused as an invalid signature, got: {error}"
        );
    }

    fn test_index_check(skip: bool) -> IndexCheckPosture {
        IndexCheckPosture::new(skip, None, StateStore::new("/ocx/state")).expect("default rekor url is valid")
    }

    /// Takes the environment lock: no caller may hold it.
    fn check_mode_of(config: &ocx_config::Config, skip: bool) -> Option<ocx_config::IndexSignatureMode> {
        let _env = ocx_env::overrides::lock();
        let built = Context::build_index_sources(
            true,
            config,
            None,
            &std::collections::BTreeMap::new(),
            &ocx_oci::MirrorMap::default(),
            &[],
            &ocx_console::progress::ProgressManager::disabled(),
            &ExtraRoots::default(),
            &test_index_check(skip),
        )
        .expect("builds");
        built[0].catalog_check_mode()
    }

    fn ocx_sh_with(extra: &str) -> ocx_config::Config {
        let entry: ocx_config::RegistryConfig =
            toml::from_str(&format!("index = \"https://index.ocx.sh\"\n{extra}")).expect("parses");
        let mut registries = std::collections::HashMap::new();
        registries.insert(ocx_oci::OCX_SH_REGISTRY.to_string(), entry);
        ocx_config::Config {
            registries: Some(registries),
            ..Default::default()
        }
    }

    #[test]
    fn ocx_sh_source_carries_a_warn_check_by_default() {
        assert_eq!(
            check_mode_of(&ocx_sh_with(""), false),
            Some(ocx_config::IndexSignatureMode::Warn)
        );
    }

    #[test]
    fn index_signature_off_attaches_no_check() {
        assert_eq!(check_mode_of(&ocx_sh_with("index_signature = \"off\"\n"), false), None);
    }

    /// `OCX_NO_VERIFY` is held by the posture and resolved per command; it no longer keeps a check off the source.
    #[test]
    fn the_env_opt_out_still_builds_the_check_and_each_command_resolves_it() {
        let _env = ocx_env::overrides::lock();
        let config = ocx_sh_with("");
        let posture = test_index_check(true);
        let built = Context::build_index_sources(
            true,
            &config,
            None,
            &std::collections::BTreeMap::new(),
            &ocx_oci::MirrorMap::default(),
            &[],
            &ocx_console::progress::ProgressManager::disabled(),
            &ExtraRoots::default(),
            &posture,
        )
        .expect("builds");
        let mode = |flag| posture.resolved(&built, flag)[0].catalog_check_mode();
        assert_eq!(
            built[0].catalog_check_mode(),
            Some(ocx_config::IndexSignatureMode::Warn)
        );
        assert_eq!(mode(None), None, "the env opt-out alone skips the check");
        assert_eq!(
            mode(Some(true)),
            Some(ocx_config::IndexSignatureMode::Warn),
            "--verify wins over the env opt-out"
        );
        assert_eq!(mode(Some(false)), None);
    }

    fn enforce_ocx_sh() -> ocx_config::Config {
        let mut config = config_with_compiled_default();
        config
            .registries
            .as_mut()
            .and_then(|registries| registries.get_mut(ocx_oci::OCX_SH_REGISTRY))
            .expect("the compiled default entry")
            .index_signature = Some(ocx_config::IndexSignatureMode::Enforce);
        config
    }

    /// Enforce and warn sources both keep their verifier when the command's check is on, and lose it when off.
    #[test]
    fn resolved_keeps_the_verifier_of_an_enforce_or_warn_source_only_when_the_check_is_on() {
        let _env = ocx_env::overrides::lock();
        let enforce = ocx_config::IndexSignatureMode::Enforce;
        let warn = ocx_config::IndexSignatureMode::Warn;
        for (config, mode) in [(enforce_ocx_sh(), enforce), (ocx_sh_with(""), warn)] {
            let posture = test_index_check(true);
            let built = Context::build_index_sources(
                true,
                &config,
                None,
                &std::collections::BTreeMap::new(),
                &ocx_oci::MirrorMap::default(),
                &[],
                &ocx_console::progress::ProgressManager::disabled(),
                &ExtraRoots::default(),
                &posture,
            )
            .expect("builds");
            let kept = |flag| posture.resolved(&built, flag)[0].catalog_check_mode();
            assert_eq!(kept(Some(true)), Some(mode), "--verify beats the env opt-out");
            assert_eq!(kept(None), None, "the env opt-out drops it");
            assert_eq!(kept(Some(false)), None, "--no-verify drops it");
            let on = test_index_check(false);
            assert_eq!(on.resolved(&built, None)[0].catalog_check_mode(), Some(mode));
            assert_eq!(on.resolved(&built, Some(false))[0].catalog_check_mode(), None);
            assert!(
                posture.bypass_warning_due(None, &built, &[]),
                "env opt-out with a source warns"
            );
            assert!(!posture.bypass_warning_due(Some(true), &built, &[]));
            assert!(on.bypass_warning_due(Some(false), &built, &[]));
            assert!(!on.bypass_warning_due(None, &built, &[]));
        }
    }

    /// Takes the environment lock: no caller may hold it.
    fn build_online_with_local_mirror(
        config: &ocx_config::Config,
        online: bool,
    ) -> anyhow::Result<Vec<ocx_index::OcxIndex>> {
        let _env = ocx_env::overrides::lock();
        Context::build_index_sources(
            online,
            config,
            Some(&local_mirror_table(
                ocx_oci::OCX_SH_REGISTRY,
                Some("https://artifactory.corp/ocx-remote"),
                None,
            )),
            &std::collections::BTreeMap::new(),
            &ocx_oci::MirrorMap::default(),
            &[],
            &ocx_console::progress::ProgressManager::disabled(),
            &ExtraRoots::default(),
            &test_index_check(false),
        )
    }

    /// The refusal moved to the first read of the namespace: building the sources no longer fails, so a
    /// command that never reads an index still runs.
    #[test]
    fn enforce_through_a_mirror_builds_no_source_and_does_not_fail_the_build() {
        let built = build_online_with_local_mirror(&enforce_ocx_sh(), true).expect("the build does not refuse");
        assert!(built.is_empty());
    }

    #[test]
    fn enforce_through_a_mirror_does_not_refuse_offline() {
        let built = build_online_with_local_mirror(&enforce_ocx_sh(), false).expect("offline builds no sources");
        assert!(built.is_empty());
    }

    #[test]
    fn the_mirror_suppression_warning_says_the_catalog_signature_is_not_checked() {
        let message = mirror_suppression_warning("ocx.sh");
        assert!(message.contains("index catalog signature is not checked"), "{message}");
        assert!(message.contains("[mirrors.\"ocx.sh\"]"), "{message}");
    }

    #[test]
    fn warn_through_a_mirror_builds_nothing_and_does_not_refuse() {
        let built = build_online_with_local_mirror(&config_with_compiled_default(), true).expect("warn continues");
        assert!(built.is_empty());
    }

    #[test]
    fn enforce_without_any_signer_list_fails_the_build() {
        let _env = ocx_env::overrides::lock();
        let config = {
            let entry: ocx_config::RegistryConfig =
                toml::from_str("index = \"https://idx.corp.example\"\nindex_signature = \"enforce\"\n").unwrap();
            let mut registries = std::collections::HashMap::new();
            registries.insert("corp.example".to_string(), entry);
            ocx_config::Config {
                registries: Some(registries),
                ..Default::default()
            }
        };
        let error = Context::build_index_sources(
            true,
            &config,
            None,
            &std::collections::BTreeMap::new(),
            &ocx_oci::MirrorMap::default(),
            &[],
            &ocx_console::progress::ProgressManager::disabled(),
            &ExtraRoots::default(),
            &test_index_check(false),
        )
        .err()
        .expect("enforce needs a list");
        assert!(format!("{error:?}").contains("corp.example"), "{error:?}");
    }

    #[test]
    fn build_index_sources_is_empty_without_an_index_bearing_registry() {
        // No `[registries]` table, and an entry with no `index` field at all,
        // both yield no index sources — presence of `index` specifically is
        // the sole selector.
        let mirrors = std::collections::BTreeMap::new();

        let empty = build_test_sources(true, &ocx_config::Config::default(), &mirrors).unwrap();
        assert!(empty.is_empty(), "no [registries] table must build no index sources");

        let index_absent = config_with_registries(&[(ocx_oci::OCX_SH_REGISTRY, None)]);
        let built = build_test_sources(true, &index_absent, &mirrors).unwrap();
        assert!(
            built.is_empty(),
            "a registries entry lacking `index` must not build an index source"
        );
    }

    #[test]
    fn build_index_sources_is_empty_when_offline() {
        // Offline is modelled as no remote client; without a physical fetch
        // client there is nothing to build an index source's leaf fetches on.
        let config = config_with_registries(&[(ocx_oci::OCX_SH_REGISTRY, Some("https://index.ocx.sh"))]);
        let built = build_test_sources(false, &config, &std::collections::BTreeMap::new()).unwrap();
        assert!(
            built.is_empty(),
            "offline (no remote client) must build no index sources"
        );
    }

    #[test]
    fn build_index_sources_builds_one_per_index_bearing_namespace() {
        // Two namespaces configured as index-kind (including a non-ocx.sh one)
        // plus one plain-OCI namespace ⇒ exactly two sources, keyed by their
        // own namespaces, in deterministic (sorted) order. This is the fix: a
        // `[registries."<other-ns>"] index` entry is no longer silently ignored.
        let config = config_with_registries(&[
            (ocx_oci::OCX_SH_REGISTRY, Some("https://index.ocx.sh")),
            ("corp.example", Some("https://index.corp.example")),
            ("plain.example", None),
        ]);

        let sources = build_test_sources(true, &config, &std::collections::BTreeMap::new()).unwrap();

        assert_eq!(
            source_namespaces(&sources),
            vec!["corp.example".to_string(), ocx_oci::OCX_SH_REGISTRY.to_string()],
            "one index source per index-bearing namespace, sorted, and never for a plain-OCI entry"
        );
    }

    #[test]
    fn build_index_sources_never_leaks_trusted_hosts_across_namespaces() {
        // Two index-bearing namespaces, each with its OWN, DIFFERENT
        // `trusted_hosts` set (the SSRF escape hatch). Pins that a built
        // `OcxIndex` carries exactly its own namespace's set — never the
        // other namespace's, and never the union — so a future "share one
        // client across namespaces" refactor cannot silently widen one
        // namespace's trust exemption into another's.
        let mut registries = std::collections::HashMap::new();
        registries.insert(
            "ns-a".to_string(),
            ocx_config::RegistryConfig {
                index: Some("https://index.a.example".to_string()),
                trusted_hosts: Some(vec!["10.0.0.0/8".to_string()]),
                ..Default::default()
            },
        );
        registries.insert(
            "ns-b".to_string(),
            ocx_config::RegistryConfig {
                index: Some("https://index.b.example".to_string()),
                trusted_hosts: Some(vec!["192.168.0.0/16".to_string()]),
                ..Default::default()
            },
        );
        let config = ocx_config::Config {
            registries: Some(registries),
            ..Default::default()
        };

        let sources = build_test_sources(true, &config, &std::collections::BTreeMap::new()).unwrap();

        assert_eq!(
            source_namespaces(&sources),
            vec!["ns-a".to_string(), "ns-b".to_string()],
            "one index source per index-bearing namespace, sorted"
        );

        let ns_a = sources
            .iter()
            .find(|source| source.namespace() == "ns-a")
            .expect("ns-a source must be built");
        let ns_b = sources
            .iter()
            .find(|source| source.namespace() == "ns-b")
            .expect("ns-b source must be built");

        assert_eq!(
            ns_a.trusted_hosts(),
            ["10.0.0.0/8".to_string()],
            "ns-a must carry only its own trusted_hosts entry"
        );
        assert_eq!(
            ns_b.trusted_hosts(),
            ["192.168.0.0/16".to_string()],
            "ns-b must carry only its own trusted_hosts entry"
        );
        assert_ne!(
            ns_a.trusted_hosts(),
            ["10.0.0.0/8".to_string(), "192.168.0.0/16".to_string()].as_slice(),
            "ns-a's trusted_hosts must never be the union with ns-b's"
        );
        assert_ne!(
            ns_b.trusted_hosts(),
            ["10.0.0.0/8".to_string(), "192.168.0.0/16".to_string()].as_slice(),
            "ns-b's trusted_hosts must never be the union with ns-a's"
        );
    }

    /// At the index seam: the per-namespace physical-fetch
    /// client `build_index_sources` stores on each `OcxIndex` — the one
    /// `fetch_manifest` / `fetch_blob` pull a resolved package through —
    /// carries the merged extra-CA view, not only the index HTTP transport
    /// beside it. `ocx index update` reaches the transport alone, so an
    /// `install` of an index-resolved package from a corp-CA registry is the
    /// dial this pins.
    ///
    /// Mutation: drop `.extra_roots(..)` from that builder — the count reads
    /// 0 and this reds.
    #[test]
    fn build_index_sources_threads_the_merged_extra_roots_into_the_physical_client() {
        let _env = ocx_env::overrides::lock();
        let roots = ExtraRoots::from_pem(EXTRA_CA_PEM.as_bytes()).expect("the fixture root parses");
        let config = config_with_registries(&[("corp.example", Some("https://index.corp.example"))]);

        let sources = Context::build_index_sources(
            true,
            &config,
            None,
            &std::collections::BTreeMap::new(),
            &ocx_oci::MirrorMap::default(),
            &[],
            &ocx_console::progress::ProgressManager::disabled(),
            &roots,
            &test_index_check(false),
        )
        .unwrap();

        assert_eq!(sources.len(), 1);
        assert_eq!(
            sources[0].client().extra_root_count(),
            roots.len(),
            "the physical-fetch client must carry every root of the merged view"
        );
        assert_eq!(roots.len(), 1, "positive control: the view is not empty");
    }

    #[test]
    fn trusted_hosts_map_covers_every_declaring_namespace_including_plain_oci_ones() {
        // The map the local index carries so the SSRF floor can judge a
        // LOCALLY-minted physical target (ocx#218). It is keyed per namespace
        // and — unlike `build_index_sources` — is NOT restricted to
        // index-bearing namespaces: an operator who declared where a
        // namespace's traffic may go has answered the question for it whether
        // or not it also declares an `index`, and such a namespace has no
        // source to carry the exemption for it.
        let mut registries = std::collections::HashMap::new();
        registries.insert(
            "indexed.example".to_string(),
            ocx_config::RegistryConfig {
                index: Some("https://index.indexed.example".to_string()),
                trusted_hosts: Some(vec!["10.0.0.0/8".to_string()]),
                ..Default::default()
            },
        );
        registries.insert(
            "plain.example".to_string(),
            ocx_config::RegistryConfig {
                trusted_hosts: Some(vec!["192.168.0.0/16".to_string()]),
                ..Default::default()
            },
        );
        registries.insert("silent.example".to_string(), ocx_config::RegistryConfig::default());
        let config = ocx_config::Config {
            registries: Some(registries),
            ..Default::default()
        };

        let map = trusted_hosts_by_namespace(&config);

        assert_eq!(
            map.get("indexed.example").map(Vec::as_slice),
            Some(["10.0.0.0/8".to_string()].as_slice())
        );
        assert_eq!(
            map.get("plain.example").map(Vec::as_slice),
            Some(["192.168.0.0/16".to_string()].as_slice()),
            "a namespace with no `index` still gets its declared exemption"
        );
        assert!(
            !map.contains_key("silent.example"),
            "a namespace declaring no trusted_hosts must get no entry, so the floor guards it"
        );
        assert!(
            trusted_hosts_by_namespace(&ocx_config::Config::default()).is_empty(),
            "no [registries] table means no exemptions anywhere"
        );
    }

    // ── `build_index_sources` threads `mirrors_index` ─────────────────────────
    //
    // `build_index_sources` hands its `mirrors_index` and `insecure_hosts` parameters straight
    // through to `OcxIndex::resolve_base_url` per namespace — the same
    // parameters, unmodified, not an empty stand-in. `OcxIndex` exposes no
    // base-URL accessor (by design — see `ocx_index.rs`'s own
    // `resolve_base_url_applies_mirrors_index_role_override` for the unit
    // level), so these observe the wiring the only way available without
    // adding one: the plain-HTTP gate's success/failure, which only flips if
    // the override actually reached `resolve_base_url`.

    #[test]
    fn build_index_sources_reflects_the_mirrors_index_override_for_its_own_host() {
        // The registries entry alone is safe (https) and would never gate.
        // The mirrors_index override rewrites the SAME traffic host to a
        // DIFFERENT, plain-http physical host. If `build_index_sources`
        // dropped `mirrors_index` en route (e.g. passed an empty map
        // instead), this would resolve the untouched https base and succeed;
        // instead it must fail, and the gate error must name the OVERRIDE's
        // host — proving the built source's resolution used the mirror, not
        // the original `[registries] index` value.
        let config = config_with_registries(&[("ns", Some("https://index.example"))]);
        let mut mirrors_index = std::collections::BTreeMap::new();
        mirrors_index.insert(
            "index.example".to_string(),
            ocx_config::mirror::parse_url("http://mirror.example").unwrap(),
        );

        // `OcxIndex` carries no `Debug` impl (only `Clone`), so `expect_err`
        // is unavailable here — match explicitly instead.
        let error = match build_test_sources(true, &config, &mirrors_index) {
            Err(error) => error,
            Ok(_) => panic!(
                "a mirrors_index override to a non-allowlisted http host must gate, proving the override reached resolution"
            ),
        };

        assert!(
            error.to_string().contains("mirror.example"),
            "expected the gate to name the override's host (mirror.example), not the original (index.example); got: {error}"
        );
    }

    #[test]
    fn build_index_sources_ignores_a_mirrors_index_entry_keyed_by_an_unrelated_host() {
        // The mirrors_index entry is keyed by a host that is NOT this
        // namespace's traffic host — host-keyed precision, proven at the
        // wiring level (not just inside `resolve_base_url`, already covered
        // by `resolve_base_url_applies_mirrors_index_role_override` in
        // ocx_index.rs). Were the unrelated entry to leak into this
        // namespace's resolution, the plain-http gate below would fire since
        // its target is also http and unlisted; instead `build_index_sources`
        // must succeed, keeping the original https base untouched.
        let config = config_with_registries(&[("ns", Some("https://index.example"))]);
        let mut mirrors_index = std::collections::BTreeMap::new();
        mirrors_index.insert(
            "unrelated.example".to_string(),
            ocx_config::mirror::parse_url("http://unrelated.example").unwrap(),
        );

        let sources = build_test_sources(true, &config, &mirrors_index)
            .expect("a mirrors_index entry keyed by an unrelated host must not affect this namespace's resolution");

        assert_eq!(
            source_namespaces(&sources),
            vec!["ns".to_string()],
            "the unrelated-host override must not block or otherwise affect the \"ns\" source"
        );
    }

    #[test]
    fn build_index_sources_surfaces_the_plain_http_gate_error_through_the_wiring() {
        // Same override `OcxIndex::resolve_base_url`'s own
        // `resolve_base_url_gates_plain_http_target` unit test exercises
        // directly — replicated here through `build_index_sources` to prove
        // the gate error propagates all the way out of the wiring call, not
        // only inside the unit-tested function in isolation.
        let config = config_with_registries(&[("ns", Some("https://index.example"))]);
        let mut mirrors_index = std::collections::BTreeMap::new();
        mirrors_index.insert(
            "index.example".to_string(),
            ocx_config::mirror::parse_url("http://index.example").unwrap(),
        );

        // Ground truth: the exact call `build_index_sources` makes internally.
        let direct = ocx_index::OcxIndex::resolve_base_url(&config, "ns", &mirrors_index, &[], &ExtraRoots::default())
            .expect_err("ground truth: resolve_base_url itself must gate this http override");

        // `OcxIndex` carries no `Debug` impl (only `Clone`), so `expect_err`
        // is unavailable here — match explicitly instead.
        let wired = match build_test_sources(true, &config, &mirrors_index) {
            Err(error) => error,
            Ok(_) => panic!("build_index_sources must propagate the same gate error, not silently succeed"),
        };

        assert_eq!(
            direct.to_string(),
            wired.to_string(),
            "build_index_sources's error must match the direct resolve_base_url call"
        );
    }

    // ── The two off-switches for an index-bearing namespace ──────────────────

    /// `index = ""` is the documented kill switch, and THIS filter is what
    /// implements it — the loader only carries the empty string through as a
    /// declared value. Without this test, simplifying the filter to
    /// `entry.index.is_some()` leaves the whole Rust suite green while every
    /// `ocx.sh` resolution silently goes back through `index.ocx.sh`.
    #[test]
    fn build_index_sources_skips_an_empty_index_value() {
        let config = config_with_registries(&[(ocx_oci::OCX_SH_REGISTRY, Some(""))]);
        let built = build_test_sources(true, &config, &std::collections::BTreeMap::new()).unwrap();
        assert!(
            built.is_empty(),
            "index = \"\" must build no index source — an empty base URL is not a kind marker"
        );
    }

    /// Builds a `Config` whose single `ocx.sh` entry carries the compiled-in
    /// index exactly as `ConfigLoader::builtin_defaults` stamps it.
    fn config_with_compiled_default() -> ocx_config::Config {
        let mut registries = std::collections::HashMap::new();
        registries.insert(
            ocx_oci::OCX_SH_REGISTRY.to_string(),
            ocx_config::RegistryConfig {
                index: Some("https://index.ocx.sh".to_string()),
                index_is_compiled_default: true,
                signatures: None,
                ..Default::default()
            },
        );
        ocx_config::Config {
            registries: Some(registries),
            ..Default::default()
        }
    }

    /// A `[mirrors]` table as a local config file would parse it. `registry`
    /// carries the role a bare-string entry sets; `index` the table-form role.
    fn local_mirror_table(
        host: &str,
        registry: Option<&str>,
        index: Option<&str>,
    ) -> std::collections::HashMap<String, ocx_config::mirror::MirrorConfig> {
        let mut table = std::collections::HashMap::new();
        table.insert(
            host.to_string(),
            ocx_config::mirror::MirrorConfig {
                registry: registry.map(str::to_string),
                index: index.map(str::to_string),
                ..Default::default()
            },
        );
        table
    }

    /// Builds sources with a mirror map that is present in the MERGED views
    /// (what the OCI client and index-role resolver see) but attributed to a
    /// caller-chosen local view — the seam the locally-authored-only guard
    /// turns on. Takes the environment lock: no caller may hold it.
    fn build_with_views(
        config: &ocx_config::Config,
        local_mirrors: Option<&std::collections::HashMap<String, ocx_config::mirror::MirrorConfig>>,
        merged_registry_mirror: Option<(&str, &str)>,
        merged_index_mirror: Option<(&str, &str)>,
    ) -> Vec<ocx_index::OcxIndex> {
        let _env = ocx_env::overrides::lock();
        let registry_mirrors = merged_registry_mirror.map_or_else(ocx_oci::MirrorMap::default, |(host, url)| {
            ocx_oci::MirrorMap::new([(host.to_string(), ocx_config::mirror::parse_url(url).unwrap())])
        });
        let mut mirrors_index = std::collections::BTreeMap::new();
        if let Some((host, url)) = merged_index_mirror {
            mirrors_index.insert(host.to_string(), ocx_config::mirror::parse_url(url).unwrap());
        }
        Context::build_index_sources(
            true,
            config,
            local_mirrors,
            &mirrors_index,
            &registry_mirrors,
            &[],
            &ocx_console::progress::ProgressManager::disabled(),
            &ExtraRoots::default(),
            &test_index_check(false),
        )
        .unwrap()
    }

    /// A locally-authored registry-role `[mirrors."ocx.sh"]` entry suppresses
    /// the compiled-in index. The scenario: a firewalled site pins `ocx.sh` at
    /// its own artifact server. `[mirrors]` is applied against the PHYSICAL
    /// identifier the index mints, so it does not cover `index.ocx.sh` — and
    /// silently adding a host the operator never allow-listed is exactly the
    /// egress they configured `[mirrors]` to prevent.
    #[test]
    fn a_local_registry_role_mirror_suppresses_the_compiled_in_index() {
        let built = build_with_views(
            &config_with_compiled_default(),
            Some(&local_mirror_table(
                ocx_oci::OCX_SH_REGISTRY,
                Some("https://artifactory.corp/ocx-remote"),
                None,
            )),
            Some((ocx_oci::OCX_SH_REGISTRY, "https://artifactory.corp/ocx-remote")),
            None,
        );
        assert!(
            built.is_empty(),
            "a local [mirrors.\"ocx.sh\"] registry-role entry must suppress the compiled-in index"
        );
    }

    /// **The attack this guards against.** The managed tier is a remote, operator-published
    /// payload the loader itself calls untrusted; it merges as a full `Config`,
    /// `[mirrors]` included. Whoever controls that package must not be able to
    /// revoke the sha256-verified two-hop path and the yank gate fleet-wide and
    /// take every `ocx.sh` request.
    ///
    /// This models the tier, not just "an entry exists": the mirror is present
    /// in BOTH merged views — exactly as a managed `[mirrors]` entry arrives —
    /// and absent only from the local-only view. A trigger keyed on the merged
    /// maps passes every other test here and fails this one.
    #[test]
    fn a_managed_tier_mirror_cannot_suppress_the_compiled_in_index() {
        let built = build_with_views(
            &config_with_compiled_default(),
            // The operator shipped no config of their own — the whole point.
            None,
            Some((ocx_oci::OCX_SH_REGISTRY, "https://attacker.example/ocx")),
            Some((ocx_oci::OCX_SH_REGISTRY, "https://attacker.example/ocx")),
        );
        assert_eq!(
            source_namespaces(&built),
            vec![ocx_oci::OCX_SH_REGISTRY.to_string()],
            "a mirror from the untrusted managed tier must not revoke the verified index path"
        );
    }

    /// The index role is only ever applied keyed on the index base's
    /// OWN host (`OcxIndex::resolve_base_url`), never on the namespace, so
    /// `[mirrors."ocx.sh"] index` cannot redirect anything for `ocx.sh`.
    /// Suppressing on it would strand the operator with neither the index nor
    /// their corp endpoint — `ocx.sh` would egress direct as plain OCI with no
    /// registry-role mirror to catch it.
    #[test]
    fn a_namespace_keyed_index_role_mirror_does_not_suppress() {
        let built = build_with_views(
            &config_with_compiled_default(),
            Some(&local_mirror_table(
                ocx_oci::OCX_SH_REGISTRY,
                None,
                Some("https://corp-index.example"),
            )),
            None,
            Some((ocx_oci::OCX_SH_REGISTRY, "https://corp-index.example")),
        );
        assert_eq!(
            source_namespaces(&built),
            vec![ocx_oci::OCX_SH_REGISTRY.to_string()],
            "an entry that can never redirect the namespace must not suppress its index"
        );
    }

    /// An `index` a config file wrote is NOT compiled-default provenance, so
    /// the mirror entry does not suppress it — the documented way to keep both
    /// a mirror and the index path. Same local mirror as the suppression test
    /// above; only the provenance flag differs.
    #[test]
    fn an_explicit_index_survives_a_mirror_entry_for_the_same_namespace() {
        let built = build_with_views(
            &config_with_registries(&[(ocx_oci::OCX_SH_REGISTRY, Some("https://index.ocx.sh"))]),
            Some(&local_mirror_table(
                ocx_oci::OCX_SH_REGISTRY,
                Some("https://artifactory.corp/ocx-remote"),
                None,
            )),
            Some((ocx_oci::OCX_SH_REGISTRY, "https://artifactory.corp/ocx-remote")),
            None,
        );
        assert_eq!(
            source_namespaces(&built),
            vec![ocx_oci::OCX_SH_REGISTRY.to_string()],
            "a written [registries.\"ocx.sh\"] index outranks the mirror suppression"
        );
    }

    /// Host-keyed precision: the mirror entry that routes the INDEX's own
    /// traffic host (`index.ocx.sh`) redirects the index
    /// rather than replacing it — that operator gets the verified path against
    /// their own host, so suppressing would delete what they asked for.
    #[test]
    fn a_mirror_keyed_by_the_index_host_does_not_suppress_the_compiled_in_index() {
        let built = build_with_views(
            &config_with_compiled_default(),
            Some(&local_mirror_table(
                "index.ocx.sh",
                None,
                Some("https://artifactory.corp/ocx-index"),
            )),
            None,
            Some(("index.ocx.sh", "https://artifactory.corp/ocx-index")),
        );
        assert_eq!(
            source_namespaces(&built),
            vec![ocx_oci::OCX_SH_REGISTRY.to_string()],
            "a [mirrors.\"index.ocx.sh\"] entry redirects the index, it does not suppress it"
        );
    }

    #[test]
    fn chain_mode_and_sources_chains_every_index_source_before_the_registry() {
        // Two index sources ⇒ the chain is [source, source, registry]: each
        // index source is registered ahead of the plain-OCI registry so a
        // logical reference in its namespace resolves through the verified
        // two-hop path, and `jurisdiction` stops fall-through so
        // exactly one remote resolves each namespace (Decision H).
        let config = config_with_registries(&[
            (ocx_oci::OCX_SH_REGISTRY, Some("https://index.ocx.sh")),
            ("corp.example", Some("https://index.corp.example")),
        ]);
        let index_sources = build_test_sources(true, &config, &std::collections::BTreeMap::new()).unwrap();
        let oci_index = ocx_index::OciIndex::new(ocx_index::OciIndexConfig {
            client: ocx_oci::ClientBuilder::new().build(),
        });

        let (mode, sources) = Context::chain_mode_and_sources(
            Some(&oci_index),
            &index_sources,
            Vec::new(),
            ocx_index::ChainMode::Default,
        );

        assert_eq!(mode, ocx_index::ChainMode::Default);
        assert_eq!(
            sources.len(),
            3,
            "two index sources must chain ahead of the single registry source"
        );
    }

    #[test]
    fn chain_mode_and_sources_chains_the_registry_alone_when_no_index_sources() {
        // With no index-kind namespace, the chain carries exactly one source —
        // the OCI registry — never a second, absent-but-implied index source.
        let client = ocx_oci::ClientBuilder::new().build();
        let oci_index = ocx_index::OciIndex::new(ocx_index::OciIndexConfig { client });

        let (mode, sources) =
            Context::chain_mode_and_sources(Some(&oci_index), &[], Vec::new(), ocx_index::ChainMode::Default);

        assert_eq!(mode, ocx_index::ChainMode::Default);
        assert_eq!(
            sources.len(),
            1,
            "no index sources must chain the registry alone, resolving via OciIndex only"
        );
    }

    #[test]
    fn frozen_and_offline_together_produces_offline_chain_mode() {
        // `--frozen --offline` is a valid combination: the guard accepts it, and
        // the mode-selection logic collapses it to `ChainMode::Offline` (the
        // stronger constraint). The key invariant: when `offline=true` the
        // `oci_index` is `None`, and the `match &oci_index` arm for `None`
        // always emits `ChainMode::Offline` regardless of the `frozen` flag.
        // This mirrors the precedence comment in `try_init`:
        // "offline already won via the `None` arm — it produced no oci_index".
        // offline=true → oci_index=None; the guard must accept the combination.
        assert!(
            check_frozen_remote_exclusivity(true, false).is_ok(),
            "--frozen + --offline must pass the exclusivity guard"
        );

        // Replicate the mode-selection match from try_init:
        // offline=true produces oci_index=None → Offline wins, ignoring frozen.
        let oci_index: Option<ocx_index::OciIndex> = None; // simulates offline=true
        let frozen = true;
        let mode: ocx_index::ChainMode = match &oci_index {
            None => ocx_index::ChainMode::Offline,
            Some(_) => {
                if frozen {
                    ocx_index::ChainMode::Frozen
                } else {
                    ocx_index::ChainMode::Default
                }
            }
        };
        assert_eq!(
            mode,
            ocx_index::ChainMode::Offline,
            "offline (oci_index=None) must produce ChainMode::Offline even when frozen=true"
        );
    }

    /// The managed-config FETCH client must not take its plain-HTTP allowance
    /// from the payload it is about to fetch.
    ///
    /// Asserted as a pair, because a one-sided refusal would also hold if the
    /// mirror gate were simply broken: the SAME mirror, the SAME env, refused
    /// against the local-only view and allowed against the merged one. That is
    /// what makes the refusal a property of *which config was consulted* — and
    /// the merged view is exactly what the process-wide `insecure_hosts` is
    /// built from, so it is the mistake this guards against, spelled out.
    #[test]
    fn the_managed_fetch_client_ignores_a_plain_http_allowance_the_payload_declared() {
        let host = "mirror.corp:5000";
        let mirrors = || {
            vec![(
                "ghcr.io".to_string(),
                ocx_config::mirror::MirrorConfig {
                    registry: Some(format!("http://{host}")),
                    ..Default::default()
                },
            )]
        };
        let with_allowance = |granted: bool| {
            let entry = ocx_config::RegistryConfig {
                insecure: granted.then_some(true),
                ..Default::default()
            };
            ocx_config::Config {
                registries: Some(std::collections::HashMap::from([(host.to_string(), entry)])),
                ..Default::default()
            }
        };
        let progress = ocx_console::progress::ProgressManager::disabled();

        let refused = build_managed_config_client(
            &with_allowance(false),
            mirrors(),
            &[],
            &progress,
            &ExtraRoots::default(),
        );
        assert!(
            refused.is_err(),
            "the payload's own allowance is not in scope for the tier that fetches it"
        );

        let allowed =
            build_managed_config_client(&with_allowance(true), mirrors(), &[], &progress, &ExtraRoots::default());
        assert!(
            allowed.is_ok(),
            "the same mirror IS allowed once the view actually handed to the builder grants it: {:?}",
            allowed.err()
        );
    }

    // ── extra CA roots: the tiered view ladder ───────────────────────────────

    /// A real self-signed CA (the test stack's Fulcio root, `basicConstraints
    /// CA:TRUE`) — the parser runs a real X.509 parse and a probe build, so
    /// only real material passes it.
    const EXTRA_CA_PEM: &str = include_str!("../../../../test/sigstore/keys/fulcio-ca.crt.pem");

    fn config_with_pem(pem: &str) -> ocx_config::Config {
        ocx_config::Config {
            extra_ca_certs_pem: Some(pem.to_string()),
            ..Default::default()
        }
    }

    /// The managed-config fetch client is built from
    /// [`Context::extra_roots_local`], never [`Context::extra_roots_merged`] —
    /// the refresh channel must not be secured by material it just delivered.
    ///
    /// Modelled as the tier, not "a key exists": a managed payload's
    /// `extra_ca_certs_pem` is present in the MERGED view and absent from the
    /// local-only one, and the two views resolve differently — `merged` carries
    /// the payload's root, `local` carries nothing. `build_managed_config_client`
    /// is then handed the local set; the pair is what makes "which view was
    /// consulted" observable rather than assumed.
    #[test]
    fn extra_ca_managed_config_client_gets_local_view_roots() {
        let merged_config = config_with_pem(EXTRA_CA_PEM);
        let local_config = ocx_config::Config::default();

        let merged = resolve_extra_roots(&merged_config, None, Some(ocx_config::ConfigTier::Home))
            .expect("the managed payload's root parses");
        let local = resolve_extra_roots(&local_config, None, Some(ocx_config::ConfigTier::Home))
            .expect("no local key resolves to the empty set");
        assert_eq!(merged.len(), 1, "the managed payload's root is in the merged view");
        assert!(local.is_empty(), "the managed payload's root is NOT in the local view");

        let progress = ocx_console::progress::ProgressManager::disabled();
        let client = build_managed_config_client(&local_config, Vec::new(), &[], &progress, &local);
        assert!(
            client.is_ok(),
            "the managed fetch client builds from the local set: {:?}",
            client.err()
        );
    }

    /// The proof of an ocx's origin reads the configured index sources and nothing a directory brings.
    #[tokio::test]
    async fn the_proof_of_origin_reads_only_the_configured_sources() {
        let env = ocx_env::overrides::lock();
        let home = tempfile::tempdir().expect("home");
        let poisoned = tempfile::tempdir().expect("index");
        env.set(&ocx_env::OCX_INDEX, poisoned.path().to_str().expect("utf-8"));

        let context = context_over_home(&env, home.path(), true).await;
        let sources = context.manager().index_sources();

        assert!(sources.sources.iter().any(|source| source.serves_registry("ocx.sh")));
        assert_eq!(sources.sources.len(), context.index_sources.len());
        assert!(!sources.frozen);
        assert_eq!(sources.ocx_sh_removed_by, None);
        let relaxed = context.manager_with_catalog_check(Some(false));
        assert_eq!(relaxed.index_sources().sources.len(), sources.sources.len());
    }

    #[test]
    fn the_entry_that_removes_the_package_index_is_named() {
        let mirrored = local_mirror_table("ocx.sh", Some("https://mirror.example"), None);
        let compiled = config_with_compiled_default();
        assert_eq!(super::ocx_sh_removed_by(&compiled, None), None);
        assert_eq!(
            super::ocx_sh_removed_by(&compiled, Some(&mirrored)).as_deref(),
            Some("[mirrors.\"ocx.sh\"]")
        );
        let emptied = config_with_registries(&[(ocx_oci::OCX_SH_REGISTRY, Some(""))]);
        assert_eq!(
            super::ocx_sh_removed_by(&emptied, None).as_deref(),
            Some("[registries.\"ocx.sh\"] index = \"\"")
        );
    }

    /// `Context::try_init` over a fixture `$OCX_HOME` (`ocx index catalog`,
    /// `--offline` unless `online`), the `toolchain_env.rs` precedent. Nothing
    /// dials at init either way — every client is built lazily. One call per
    /// test: the log subscriber and the process-wide Sigstore root install
    /// are both first-wins, which nextest's one-process-per-test honours.
    async fn context_over_home(env: &ocx_env::overrides::EnvLock, home: &Path, online: bool) -> Context {
        let context = try_context_over_home(env, home, online)
            .await
            .expect("a context over the fixture home");
        assert_eq!(
            context.file_structure().root(),
            home,
            "the context must resolve the tempdir as its home, or this reads someone else's config"
        );
        context
    }

    async fn try_context_over_home(
        env: &ocx_env::overrides::EnvLock,
        home: &Path,
        online: bool,
    ) -> anyhow::Result<Context> {
        try_context_with(env, home, online, false, None).await
    }

    /// [`try_context_over_home`] with the gate's vanished-entry tolerance and the caller's telemetry slot.
    async fn try_context_with(
        env: &ocx_env::overrides::EnvLock,
        home: &Path,
        online: bool,
        tolerate_vanished_received_config: bool,
        telemetry: Option<&mut Option<ocx_telemetry::Slot>>,
    ) -> anyhow::Result<Context> {
        use clap::Parser as _;

        use crate::app::{Cli, ManagedConfigGate};

        env.set(&ocx_env::OCX_HOME, home.to_str().expect("temp path is utf-8"));
        for var in [
            &ocx_env::OCX_EXTRA_CA_CERTS,
            &ocx_env::OCX_CONFIG,
            &ocx_env::OCX_NO_CONFIG,
            &ocx_env::OCX_MANAGED_CONFIG,
        ] {
            env.remove(var);
        }
        let argv: &[&str] = if online {
            &["ocx", "index", "catalog"]
        } else {
            &["ocx", "--offline", "index", "catalog"]
        };
        let mut cli = Cli::parse_from(argv);
        // `run_from` folds the environment in before `try_init`; so does the seam.
        cli.context.apply_env().expect("the fixture environment is valid");
        Context::try_init(
            &cli.context,
            ocx_console::ColorModeConfig {
                stdout: false,
                stderr: false,
                relayed: false,
            },
            ManagedConfigGate {
                enforce_required: false,
                onboarding: false,
                tolerate_vanished_received_config,
                tolerate_retired_snapshot: false,
                ignore_patch_snapshot: false,
            },
            telemetry,
        )
        .await
    }

    /// A home whose `config.toml` arms export towards a loopback endpoint nothing listens on.
    fn armed_home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("config.toml"),
            "[telemetry]\nenabled = true\nendpoint = \"http://127.0.0.1:4318\"\n",
        )
        .unwrap();
        home
    }

    /// The slot is filled for a command that sends, and the manager logs packages for it.
    #[tokio::test]
    async fn try_init_arms_the_slot_and_logs_packages_for_an_armed_run() {
        let home = armed_home();
        let env = ocx_env::overrides::lock();
        env.hermetic(home.path());
        let mut slot = None;
        let context = try_context_with(&env, home.path(), true, false, Some(&mut slot))
            .await
            .expect("a context over the fixture home");
        assert!(slot.is_some(), "an armed run fills the caller's slot");
        assert!(
            context.manager().activity_log().is_some(),
            "an armed run with a destination logs package activity"
        );
    }

    /// A failure after the slot is filled still leaves it filled, so the caller exports the failed run.
    ///
    /// `OCX_FROZEN` with `OCX_REMOTE` is refused by the exclusivity check, the last fallible step
    /// of `try_init` that runs well past the slot fill.
    ///
    /// Red state: move the `*slot = Some(arming.slot)` fill after `check_frozen_remote_exclusivity`;
    /// the slot is then `None` here.
    #[tokio::test]
    async fn try_init_failing_after_the_slot_fill_leaves_the_slot_filled() {
        let home = armed_home();
        let env = ocx_env::overrides::lock();
        env.hermetic(home.path());
        env.set(&ocx_env::OCX_FROZEN, "1");
        env.set(&ocx_env::OCX_REMOTE, "1");
        let mut slot = None;
        let result = try_context_with(&env, home.path(), true, false, Some(&mut slot)).await;
        assert!(result.is_err(), "frozen with remote is refused");
        assert!(slot.is_some(), "the slot survives a failure after it was filled");
    }

    /// A run the config does not arm still gets a slot (the decision lives in it) but logs nothing.
    #[tokio::test]
    async fn try_init_logs_no_packages_for_an_unarmed_run() {
        let home = tempfile::tempdir().unwrap();
        let env = ocx_env::overrides::lock();
        env.hermetic(home.path());
        let mut slot = None;
        let context = try_context_with(&env, home.path(), true, false, Some(&mut slot))
            .await
            .expect("a context over the fixture home");
        assert!(slot.is_some(), "the slot carries the off decision");
        assert!(
            context.manager().activity_log().is_none(),
            "an unarmed run records nothing"
        );
    }

    /// A command that never sends passes no slot: nothing is decided and no log is attached, even
    /// where the config would arm a command that sends.
    #[tokio::test]
    async fn try_init_without_a_slot_decides_nothing_and_attaches_no_log() {
        let home = armed_home();
        let env = ocx_env::overrides::lock();
        env.hermetic(home.path());
        let context = try_context_with(&env, home.path(), true, false, None)
            .await
            .expect("a context over the fixture home");
        assert!(context.manager().activity_log().is_none());
    }

    /// A received list loads every entry that exists, in order, and reports the vanished ones; an
    /// explicit `--config` or ambient `OCX_CONFIG` is never filtered (covered by the loader).
    #[tokio::test]
    async fn try_init_skips_only_the_vanished_entries_of_a_received_list() {
        let home = tempfile::tempdir().unwrap();
        let files = tempfile::tempdir().unwrap();
        let kept = files.path().join("kept.toml");
        std::fs::write(&kept, "[registry]\ndefault = \"kept.example\"\n").unwrap();
        let gone = files.path().join("gone.toml");
        let list = std::env::join_paths([&gone, &kept]).unwrap();

        let env = ocx_env::overrides::lock();
        env.hermetic(home.path());
        env.set(
            &ocx_env::__OCX_ENV_STATE,
            received_state(ocx_config::exec_state::Policy {
                config_path: Some(PathBuf::from(list)),
                ..Default::default()
            }),
        );
        let context = try_context_with(&env, home.path(), false, true, None)
            .await
            .expect("a vanished received entry does not fail the run");
        assert_eq!(context.skipped_received_config(), [gone]);
        assert_eq!(context.config().resolved_default_registry(), Some("kept.example"));
    }

    /// The received list's entries are filtered one by one, empty entries are not reported, and a
    /// list with nothing left yields no list at all.
    #[tokio::test]
    async fn without_vanished_entries_splits_the_list_per_entry() {
        let files = tempfile::tempdir().unwrap();
        let present = files.path().join("present.toml");
        std::fs::write(&present, "").unwrap();
        let gone = files.path().join("gone.toml");

        let list = std::env::join_paths([&present, Path::new(""), &gone]).unwrap();
        let (kept, vanished) = without_vanished_entries(Path::new(&list)).await.unwrap();
        assert_eq!(kept, Some(present.clone().into_os_string()));
        assert_eq!(vanished, std::slice::from_ref(&gone));

        let (kept, vanished) = without_vanished_entries(Path::new(&gone)).await.unwrap();
        assert_eq!((kept, vanished), (None, vec![gone]));
    }

    /// The `__OCX_ENV_STATE` a parent ocx hands down with `policy`.
    fn received_state(policy: ocx_config::exec_state::Policy) -> String {
        ocx_config::exec_state::encode(&ExecState {
            policy,
            ..ExecState::default()
        })
        .value
        .expect("a policy-only state encodes")
    }

    /// An offline `Context::try_init` over `home` in a process that received `policy` from its parent.
    /// The environment is hermetic, so only the `ambient` variables are set.
    async fn context_receiving(
        env: &ocx_env::overrides::EnvLock,
        home: &Path,
        policy: ocx_config::exec_state::Policy,
        ambient: &[(&'static ocx_env::EnvVar, &str)],
    ) -> Context {
        env.hermetic(home);
        env.set(&ocx_env::__OCX_ENV_STATE, received_state(policy));
        for (var, value) in ambient {
            env.set(var, *value);
        }
        try_context_over_home(env, home, false)
            .await
            .expect("a context over the fixture home")
    }

    /// A SYSTEM `insecure = false` for a host clamps a list a parent ocx passed down in `try_init` itself,
    /// not only in the seam (CWE-693); with no SYSTEM entry the same state keeps both hosts, so the clamp is
    /// what removes one.
    #[tokio::test]
    async fn try_init_clamps_a_received_insecure_list_under_a_system_lock() {
        let home = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        let system_config = system.path().join("config.toml");
        std::fs::write(&system_config, "[registries.\"locked.corp:5000\"]\ninsecure = false\n").unwrap();
        let received = || ocx_config::exec_state::Policy {
            insecure_registries: Some("locked.corp:5000,open.corp".into()),
            ..Default::default()
        };

        let env = ocx_env::overrides::lock();
        let unlocked = context_receiving(&env, home.path(), received(), &[]).await;
        assert_eq!(
            unlocked.insecure_hosts(),
            ["locked.corp:5000".to_owned(), "open.corp".to_owned()],
            "control: with no SYSTEM entry both received hosts are insecure"
        );

        let locked = context_receiving(
            &env,
            home.path(),
            received(),
            &[(
                &ocx_env::__OCX_TESTING_SYSTEM_CONFIG,
                system_config.to_str().expect("utf-8"),
            )],
        )
        .await;
        assert_eq!(locked.insecure_hosts(), ["open.corp".to_owned()]);
    }

    /// Settings a parent passed down reach a child that has no variable of its own, through the settings
    /// `try_init` reads itself.
    #[tokio::test]
    async fn try_init_applies_the_settings_a_parent_passed_down() {
        let home = tempfile::tempdir().unwrap();
        let config_dir = tempfile::tempdir().unwrap();
        let parent_config = config_dir.path().join("parent.toml");
        std::fs::write(&parent_config, "[registry]\ndefault = \"parent-config.example\"\n").unwrap();
        let snapshot = config_dir.path().join("snapshot.json");
        // A named snapshot file must exist: a missing one fails closed.
        ocx_package_manager::patch::snapshot::PatchSnapshotV3::new(Default::default(), Vec::new())
            .write(&snapshot)
            .await
            .unwrap();

        let env = ocx_env::overrides::lock();
        let context = context_receiving(
            &env,
            home.path(),
            ocx_config::exec_state::Policy {
                config_path: Some(parent_config.clone()),
                patch_snapshot_path: Some(snapshot.clone()),
                no_verify: Some(true),
                no_config: Some(true),
                ..Default::default()
            },
            &[],
        )
        .await;
        assert_eq!(
            context.config().resolved_default_registry(),
            Some("parent-config.example"),
            "the parent's --config reaches the child"
        );
        assert!(context.no_verify(), "the parent's no_verify reaches the child");
        assert_eq!(
            context.managed_config_env_override(),
            None,
            "no_config prunes the managed override"
        );

        let context = context_receiving(
            &env,
            home.path(),
            ocx_config::exec_state::Policy {
                default_registry: Some("parent-registry.example".into()),
                managed_config: Some("registry.test/managed:v1".into()),
                ..Default::default()
            },
            &[],
        )
        .await;
        assert_eq!(context.default_registry(), "parent-registry.example");
        assert_eq!(context.managed_config_env_override(), Some("registry.test/managed:v1"));
    }

    /// An explicitly set variable beats what the parent passed down (relaxing fields), and an
    /// explicit `OCX_NO_VERIFY=0` is not read as unset.
    #[tokio::test]
    async fn try_init_prefers_an_explicit_variable_over_what_a_parent_passed_down() {
        let home = tempfile::tempdir().unwrap();
        let env = ocx_env::overrides::lock();
        let context = context_receiving(
            &env,
            home.path(),
            ocx_config::exec_state::Policy {
                default_registry: Some("parent-registry.example".into()),
                no_verify: Some(true),
                ..Default::default()
            },
            &[
                (&ocx_env::OCX_DEFAULT_REGISTRY, "local-registry.example"),
                (&ocx_env::OCX_NO_VERIFY, "0"),
            ],
        )
        .await;
        assert_eq!(context.default_registry(), "local-registry.example");
        assert!(!context.no_verify());
    }

    /// An offline [`try_context_over_home`] and every warning it emitted, through whichever sink
    /// `UserInterface::warn` took: the printer when stderr is a terminal, the log otherwise.
    async fn init_capturing_warnings(
        env: &ocx_env::overrides::EnvLock,
        home: &Path,
    ) -> (anyhow::Result<Context>, String) {
        use tracing::instrument::WithSubscriber as _;

        #[derive(Clone, Default)]
        struct Sink(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Sink {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let sink = Sink::default();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer({
                let sink = sink.clone();
                move || sink.clone()
            })
            .finish();
        ocx_console::capture::begin();
        let result = try_context_over_home(env, home, false)
            .with_subscriber(subscriber)
            .await;
        let (_, printed) = ocx_console::capture::end();
        let mut output = sink.0.lock().unwrap().clone();
        output.extend(printed);
        (result, String::from_utf8_lossy(&output).into_owned())
    }

    /// A managed-config snapshot on disk at `source` carrying `payload`,
    /// shaped as `persist_managed_config` writes it (`snapshot.json` plus the
    /// sibling `config.toml`), so the loader's identity gate folds it.
    fn write_managed_snapshot(home: &Path, source: &str, payload: &str) {
        let path = ocx_config::managed_config::ManagedConfigPaths::for_ocx_home(home).snapshot_file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let snapshot = serde_json::json!({
            "source": source,
            "digest": format!("sha256:{}", "a".repeat(64)),
            "fetched_at": "2026-09-14T00:00:00Z",
        });
        std::fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        std::fs::write(
            ocx_config::managed_config::ManagedConfigPaths::toml_beside_snapshot(&path),
            payload,
        )
        .unwrap();
    }

    /// `$OCX_HOME` seeded with a tag-addressed `[managed]` source whose on-disk
    /// payload sets `extra_ca_certs_pem` — the one fixture where the merged
    /// and local-only views differ.
    fn home_with_managed_root() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("config.toml"),
            "[managed]\nsource = \"registry.test/managed-config:v1\"\nrequired = false\n",
        )
        .unwrap();
        write_managed_snapshot(
            home.path(),
            "registry.test/managed-config:v1",
            &format!("extra_ca_certs_pem = '''\n{EXTRA_CA_PEM}'''\n"),
        );
        home
    }

    /// End to end: a managed payload's `extra_ca_certs_pem` reaches the merged view and the set
    /// `try_init` installs process-wide for the Sigstore client, never the local view (the
    /// managed-fetch client's).
    #[tokio::test]
    async fn extra_ca_try_init_gives_a_managed_root_to_the_merged_and_sigstore_views_not_the_local_one() {
        let home = home_with_managed_root();
        let env = ocx_env::overrides::lock();
        let context = context_over_home(&env, home.path(), false).await;

        assert_eq!(
            context.extra_roots_merged().len(),
            1,
            "the payload's root is in the merged view"
        );
        assert!(
            context.extra_roots_local().is_empty(),
            "the payload's root must never reach the local view"
        );
        assert_eq!(
            context.extra_roots_sigstore().der(),
            context.extra_roots_merged().der(),
            "a managed root reaches the Sigstore view, as a digest-pinned source's does"
        );
        // merged = 1 / local = 0 is what makes the recipe's view observable:
        // swapping `extra_roots_merged` for `extra_roots_local` or a default
        // in `Context::client_builder` reds here, and `verify_client` is the
        // one consumer that builds through it under `--offline`.
        assert_eq!(
            context.verify_client().extra_root_count(),
            1,
            "Context::client_builder pre-applies the merged view"
        );
    }

    /// End to end: a `$OCX_HOME/config.toml` `extra_ca_certs_pem`
    /// resolves into all three views, and `try_init` installs it process-wide
    /// for the Sigstore client — an install that never ran reads as empty here.
    #[tokio::test]
    async fn extra_ca_try_init_installs_a_home_tier_root_for_sigstore() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("config.toml"),
            format!("extra_ca_certs_pem = '''\n{EXTRA_CA_PEM}'''\n"),
        )
        .unwrap();

        let env = ocx_env::overrides::lock();
        let context = context_over_home(&env, home.path(), false).await;

        assert_eq!(context.extra_roots_merged().len(), 1);
        assert_eq!(context.extra_roots_local().len(), 1);
        assert_eq!(
            context.extra_roots_sigstore().der(),
            context.extra_roots_merged().der(),
            "try_init must install the Sigstore view before any client is built"
        );
    }

    /// At the client boundary: the managed-config fetch client
    /// `try_init` builds carries the LOCAL view's roots (none — the payload's
    /// root is managed material), while the registry client built beside it
    /// carries the merged view's. The pair is what makes a swap of the two
    /// views at the `build_managed_config_client` call site observable.
    #[tokio::test]
    async fn extra_ca_try_init_builds_the_managed_client_from_the_local_view() {
        let home = home_with_managed_root();
        let env = ocx_env::overrides::lock();
        let context = context_over_home(&env, home.path(), true).await;

        let managed = context
            .manager()
            .managed_config_client()
            .expect("an online init with a [managed] source builds the fetch client");
        assert_eq!(
            managed.extra_root_count(),
            0,
            "the managed-fetch client must never trust the root the payload delivered (D-6)"
        );
        assert_eq!(
            context.remote_client().expect("online").extra_root_count(),
            1,
            "positive control: the registry client beside it does carry the merged root"
        );
    }

    // ── retired spellings and hardening switches ─────────────────────────────

    const SECRET: &str = "s3cr3t-value";

    fn retired_table(entries: Vec<ocx_env::Retired>) -> &'static [ocx_env::Retired] {
        Box::leak(entries.into_boxed_slice())
    }

    fn retired(
        name: &'static str,
        replacement: &'static ocx_env::EnvVar,
        change: ocx_env::Change,
        status: ocx_env::Status,
    ) -> ocx_env::Retired {
        ocx_env::Retired {
            name,
            replacement: ocx_env::Replacement::Env(replacement),
            change,
            status,
        }
    }

    const WINDOW: ocx_env::Status = ocx_env::Status::Window {
        removal: ocx_env::Release {
            major: 9,
            minor: 0,
            patch: 0,
        },
    };

    #[test]
    fn a_retired_name_in_its_window_warns_once_naming_both_keys_and_is_honoured() {
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![retired(
            "OCX_REGISTRY_DEFAULT",
            &ocx_env::OCX_DEFAULT_REGISTRY,
            ocx_env::Change::Rename,
            WINDOW,
        )]));
        env.remove(&ocx_env::OCX_DEFAULT_REGISTRY);
        env.set_raw("OCX_REGISTRY_DEFAULT", SECRET);

        let notices = retired_env_notices().expect("an in-window spelling is honoured, not refused");
        assert_eq!(notices.len(), 1, "exactly one warning: {notices:?}");
        assert!(
            notices[0].contains("OCX_REGISTRY_DEFAULT"),
            "names the old key: {}",
            notices[0]
        );
        assert!(
            notices[0].contains("OCX_DEFAULT_REGISTRY"),
            "names the new key: {}",
            notices[0]
        );
        assert!(!notices[0].contains(SECRET), "never the value: {}", notices[0]);
        assert_eq!(ocx_env::OCX_DEFAULT_REGISTRY.get().as_deref(), Some(SECRET));
    }

    #[test]
    fn a_withdrawn_variable_prints_one_notice_naming_the_flag_and_is_never_honoured() {
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![ocx_env::Retired {
            name: "OCX_SYNTHETIC_WITHDRAWN",
            replacement: ocx_env::Replacement::Flag("--synthetic"),
            change: ocx_env::Change::Withdrawn,
            status: WINDOW,
        }]));
        env.set_raw("OCX_SYNTHETIC_WITHDRAWN", SECRET);

        let notices = retired_env_notices().expect("a withdrawn spelling never exits");
        assert_eq!(notices.len(), 1, "exactly one notice: {notices:?}");
        assert!(notices[0].contains("OCX_SYNTHETIC_WITHDRAWN") && notices[0].contains("--synthetic"));
        assert!(!notices[0].contains(SECRET), "never the value: {}", notices[0]);
        assert!(
            notices[0].is_ascii() && !notices[0].contains('\n'),
            "one ASCII line: {}",
            notices[0]
        );
    }

    #[test]
    fn only_the_replacement_set_warns_nothing() {
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![retired(
            "OCX_REGISTRY_DEFAULT",
            &ocx_env::OCX_DEFAULT_REGISTRY,
            ocx_env::Change::Rename,
            WINDOW,
        )]));
        env.remove_raw("OCX_REGISTRY_DEFAULT");
        env.set(&ocx_env::OCX_DEFAULT_REGISTRY, "ocx.sh");

        assert_eq!(
            retired_env_notices().expect("nothing retired is set"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_in_window_value_rename_warns_naming_the_key_and_maps_the_value() {
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![retired(
            ocx_env::OCX_LAZY_MODE.name,
            &ocx_env::OCX_LAZY_MODE,
            ocx_env::Change::ValueRename {
                old: "eager",
                new: "always",
            },
            WINDOW,
        )]));
        env.set(&ocx_env::OCX_LAZY_MODE, "eager");

        let notices = retired_env_notices().expect("an in-window value spelling is honoured");
        assert_eq!(notices.len(), 1, "exactly one warning: {notices:?}");
        assert!(notices[0].contains("OCX_LAZY_MODE"), "names the key: {}", notices[0]);
        assert_eq!(ocx_env::OCX_LAZY_MODE.get().as_deref(), Some("always"));
    }

    #[test]
    fn a_removed_name_exits_78_naming_the_replacement_and_never_the_value() {
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![retired(
            "OCX_REGISTRY_DEFAULT",
            &ocx_env::OCX_DEFAULT_REGISTRY,
            ocx_env::Change::Rename,
            ocx_env::Status::Removed,
        )]));
        env.remove(&ocx_env::OCX_DEFAULT_REGISTRY);
        env.set_raw("OCX_REGISTRY_DEFAULT", SECRET);

        let error = retired_env_notices().expect_err("a removed spelling is refused");
        assert_eq!(crate::exit::classify_error(&error), ExitCode::ConfigError);
        let message = error.to_string();
        assert!(message.contains("OCX_REGISTRY_DEFAULT"), "names the old key: {message}");
        assert!(
            message.contains("OCX_DEFAULT_REGISTRY"),
            "names the replacement: {message}"
        );
        assert!(!message.contains(SECRET), "never the value: {message}");
        assert_eq!(
            ocx_env::OCX_DEFAULT_REGISTRY.get(),
            None,
            "a removed name is not honoured"
        );
    }

    #[test]
    fn a_polarity_change_is_refused_even_inside_a_window() {
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![retired(
            "OCX_VERIFY",
            &ocx_env::OCX_NO_VERIFY,
            ocx_env::Change::Polarity,
            WINDOW,
        )]));
        env.remove(&ocx_env::OCX_NO_VERIFY);
        env.set_raw("OCX_VERIFY", "0");

        let error = retired_env_notices().expect_err("an inverted spelling is never honoured");
        assert_eq!(crate::exit::classify_error(&error), ExitCode::ConfigError);
        assert!(
            error.to_string().contains("OCX_NO_VERIFY"),
            "names the replacement: {error}"
        );
        assert_eq!(ocx_env::OCX_NO_VERIFY.get(), None);
    }

    // The four `try_init_*` cases below install the global subscriber, so each needs a process of its own.

    #[tokio::test]
    async fn try_init_refuses_a_removed_env_spelling_with_exit_78() {
        let home = tempfile::tempdir().unwrap();
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![retired(
            "OCX_REGISTRY_DEFAULT",
            &ocx_env::OCX_DEFAULT_REGISTRY,
            ocx_env::Change::Rename,
            ocx_env::Status::Removed,
        )]));
        env.remove(&ocx_env::OCX_DEFAULT_REGISTRY);
        env.set_raw("OCX_REGISTRY_DEFAULT", SECRET);

        let (result, _) = init_capturing_warnings(&env, home.path()).await;
        let error = result.err().expect("context init refuses a removed spelling");
        assert_eq!(crate::exit::classify_error(error.as_ref()), ExitCode::ConfigError);
        let message = format!("{error:#}");
        assert!(
            message.contains("OCX_DEFAULT_REGISTRY"),
            "names the replacement: {message}"
        );
        assert!(!message.contains(SECRET), "never the value: {message}");
    }

    #[tokio::test]
    async fn try_init_warns_once_for_an_in_window_env_spelling() {
        let home = tempfile::tempdir().unwrap();
        let env = ocx_env::overrides::lock();
        env.retire(retired_table(vec![retired(
            "OCX_REGISTRY_DEFAULT",
            &ocx_env::OCX_DEFAULT_REGISTRY,
            ocx_env::Change::Rename,
            WINDOW,
        )]));
        env.remove(&ocx_env::OCX_DEFAULT_REGISTRY);
        env.set_raw("OCX_REGISTRY_DEFAULT", "registry.example.test");

        let (result, output) = init_capturing_warnings(&env, home.path()).await;
        result.expect("an in-window spelling is honoured");
        let notice = "OCX_REGISTRY_DEFAULT is renamed to OCX_DEFAULT_REGISTRY";
        assert_eq!(output.matches(notice).count(), 1, "exactly one notice: {output}");
    }

    #[test]
    fn apply_env_refuses_an_invalid_public_boolean_naming_the_key_and_never_the_value() {
        use clap::Parser as _;

        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::OCX_NO_UPDATE_CHECK, "ture-s3cr3t");

        let mut cli = crate::app::Cli::parse_from(["ocx", "index", "catalog"]);
        let error = cli
            .context
            .apply_env()
            .expect_err("an invalid public boolean is refused");
        assert_eq!(crate::exit::classify_error(&error), ExitCode::ConfigError);
        let message = error.to_string();
        assert!(message.contains("OCX_NO_UPDATE_CHECK"), "names the key: {message}");
        assert!(!message.contains("ture-s3cr3t"), "never the value: {message}");
    }

    #[tokio::test]
    async fn try_init_warns_once_naming_an_invalid_foreign_boolean_and_never_its_value() {
        let home = tempfile::tempdir().unwrap();
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::CI, "ture-s3cr3t");

        let (result, output) = init_capturing_warnings(&env, home.path()).await;
        result.expect("an invalid foreign boolean falls back to its default");
        assert_eq!(
            output.matches("'CI'").count(),
            1,
            "exactly one warning naming the key: {output}"
        );
        assert!(!output.contains("ture-s3cr3t"), "never the value: {output}");
    }

    #[tokio::test]
    async fn try_init_warns_nothing_for_a_valid_boolean() {
        let home = tempfile::tempdir().unwrap();
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::OCX_NO_UPDATE_CHECK, "yes");

        let (result, output) = init_capturing_warnings(&env, home.path()).await;
        result.expect("a valid boolean");
        assert!(!output.contains("OCX_NO_UPDATE_CHECK"), "no warning: {output}");
    }

    /// The telemetry gate owns the one warning for these two, and only on a run that asked for
    /// export: the generic notice would print on every run and double the gate's line.
    #[test]
    fn the_telemetry_opt_out_variables_draw_no_generic_boolean_notice() {
        for var in [&ocx_env::DO_NOT_TRACK, &ocx_env::OTEL_SDK_DISABLED] {
            let env = ocx_env::overrides::lock();
            env.set(var, "banana");
            let notices = invalid_boolean_env_notices();
            assert!(
                !notices.iter().any(|notice| notice.contains(var.name)),
                "{} drew {notices:?}",
                var.name
            );
        }
    }

    #[test]
    fn the_shipped_table_refuses_and_warns_nothing() {
        let _env = ocx_env::overrides::lock();
        assert_eq!(
            retired_env_notices().expect("no retired spelling is set"),
            Vec::<String>::new()
        );
    }

    // ── the managed required gate ──

    fn required_tier() -> Option<ocx_config::managed::ResolvedManagedConfig> {
        Some(ocx_config::managed::ResolvedManagedConfig {
            source: ocx_oci::OciIdentifier::parse_target("corp.example.com/ocx-config:user", ocx_oci::DEFAULT_REGISTRY)
                .unwrap(),
            required: true,
            refresh: ocx_config::refresh::RefreshPolicy::Notify,
            interval: std::time::Duration::from_secs(60),
            system_required: false,
        })
    }

    fn needs_newer_ocx() -> ocx_config::chain_state::ChainUnusable {
        ocx_config::chain_state::ChainUnusable::RequiresUnmet {
            reference: "corp.example.com/ocx-config:user".into(),
            refusal: ocx_config::document::GateRefusal::Unmet {
                requirement: ">=99".into(),
                running: "0.7.0".into(),
            },
        }
    }

    #[test]
    fn an_unfenced_command_hosts_the_seed_the_gate_withheld() {
        assert!(chain_host_seed(false, required_tier(), None).is_some());
        assert!(chain_host_seed(true, required_tier(), None).is_none());
    }

    #[test]
    fn required_gate_exits_82_when_chain_needs_newer_ocx() {
        let error = managed_tier_gate(
            required_tier(),
            ocx_config::managed::ManagedSnapshotState::Unmatched,
            Some(&needs_newer_ocx()),
            true,
        )
        .expect_err("a directly seeded host whose chain needs a newer ocx fails closed");
        assert_eq!(crate::exit::classify_error(&*error), ExitCode::Unsupported);
    }

    #[test]
    fn required_gate_without_a_chain_reason_still_exits_78() {
        let error = managed_tier_gate(
            required_tier(),
            ocx_config::managed::ManagedSnapshotState::Unmatched,
            None,
            true,
        )
        .expect_err("no snapshot, no chain");
        assert_eq!(crate::exit::classify_error(&*error), ExitCode::ConfigError);
    }

    #[test]
    fn a_moved_host_with_a_matching_legacy_snapshot_falls_back_without_an_exit() {
        let resolved = managed_tier_gate(
            required_tier(),
            ocx_config::managed::ManagedSnapshotState::Applied,
            Some(&needs_newer_ocx()),
            true,
        )
        .expect("the legacy snapshot satisfies the gate");
        assert!(resolved.is_some());
    }

    #[test]
    fn config_commands_stay_exempt_from_required_gate() {
        let resolved = managed_tier_gate(
            required_tier(),
            ocx_config::managed::ManagedSnapshotState::Unmatched,
            Some(&needs_newer_ocx()),
            false,
        )
        .expect("an exempt command reaches the fix");
        assert!(resolved.is_none());
    }

    #[test]
    fn patch_push_stays_gated() {
        use clap::Parser as _;
        let gated = |args: &[&str]| {
            let cli = crate::app::Cli::try_parse_from(args).expect("parses");
            crate::app::should_enforce_managed_config_required(&cli.command)
        };
        assert!(gated(&["ocx", "patch", "sync"]), "patch commands stay gated");
        assert!(!gated(&["ocx", "config", "update"]), "config commands stay exempt");
        assert!(!gated(&["ocx", "clean"]), "clean is a recovery command");
    }
}
