// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Refresh, upgrade and check of the stored config chain (ADR `adr_patch_config_v2.md` § 7.8, § 7.9, § 9.6).

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use ocx_config::Config;
use ocx_config::chain::RepositoryKey;
use ocx_config::chain_state::{
    ChainLayerState, ChainPaths, ChainState, ChainStateError, StoredChain, prune_documents, read_chain, remove_chain,
    write_document, write_pointer,
};
use ocx_config::document::{
    DocumentOrigin, GateRefusal, MAX_DOCUMENT_BYTES, MAX_SUCCESSORS, RequiresGate, parse_config_document, read_header,
};
use ocx_config::managed::{ManagedConfigError, ResolvedManagedConfig};
use ocx_oci::client::error::ClientError;
use ocx_oci::client::{DocumentLimits, FetchedDocument, ReadAddressing};
use ocx_oci::media_type::DocumentKind;
use ocx_oci::{Digest, OciIdentifier, PackageRef, PinnedPackageRef};
use ocx_package::version_spec::{compare_stated, parse_candidate};
use ocx_util::fs::LockedFile;

use super::auto_verify::ReferrerSource;
use super::config_graph::{FetchedGraph, GraphSeed};
use super::document_trust::{DelegatedPolicy, Delegations, TrustInputs, decide};
use crate::PackageManager;
use ocx_package::requires_gate::OcxRequiresGate;

/// How long a refresh that is not a background tick waits for the chain lock.
const LOCK_WAIT: Duration = Duration::from_secs(600);
/// Documents one successor offer may fetch across all candidates (ADR § 13.2).
const OFFER_DOCUMENT_BUDGET: usize = 64;

/// A config document or rule source the registry did not serve as expected.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum DocumentError {
    /// Wrong manifest kind, type or layers; or a seed whose artifact kind changed.
    #[error("'{reference}' is not the expected document artifact: {detail}")]
    #[exit(
        DataError,
        slug = "document_artifact_unexpected",
        summary = "A reference does not hold the expected document artifact; check the reference or run `ocx config setup`"
    )]
    ArtifactUnexpected {
        /// The reference fetched.
        reference: String,
        /// What was wrong.
        detail: String,
    },
    /// The registry does not serve the tag or digest of a config layer or a rule source.
    #[error("document '{reference}' is not in the registry")]
    #[exit(
        NotFound,
        slug = "document_not_found",
        summary = "A config layer or rule source is not in the registry; check the tag or digest"
    )]
    NotFound {
        /// The reference that was not served.
        reference: String,
    },
    /// A candidate chain sets a `[mirrors]` entry this host refuses; committing it would leave every command failing.
    #[error("config layer '{reference}' sets `mirrors.{key}`; the previous configuration chain is kept")]
    #[exit(delegate = source)]
    MirrorRefused {
        /// The layer that wrote the entry.
        reference: String,
        /// The upstream host key of the entry.
        key: String,
        /// The refusal the host's transport check gave.
        #[source]
        source: ocx_config::mirror::MirrorConfigError,
    },
    /// A layer needs a newer ocx than the running one (`config_requires_newer_ocx`, 82).
    #[error(transparent)]
    #[exit(delegate = 0)]
    RequiresNewerOcx(#[from] ManagedConfigError),
}

/// What the refresh needs that no document may supply: the effective seed, the host-local trust view and the
/// running version. Built by the CLI context and attached with `PackageManager::with_chain_host`.
#[derive(Debug, Clone)]
pub struct ChainHost {
    /// The effective managed seed (`[managed]` or `OCX_MANAGED_CONFIG`).
    pub seed: ResolvedManagedConfig,
    /// The host-local verification view (§ 7.11.2).
    pub trust: TrustInputs,
    /// The running ocx version, for the `requires` gate and `written_by`.
    pub running_version: String,
}

/// The root of the chain a refresh or successor evaluation works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainRoot {
    /// The root reference as written.
    pub reference: String,
    /// The host has moved to this root (`ocx config upgrade`).
    pub moved: bool,
}

/// What one refresh does (§ 7.9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshRequest {
    /// `ocx config update VERSION`: sync the root at this tag, digest or `tag@digest`.
    pub version: Option<String>,
    /// Remaining deadline of the background tick; the lock wait never exceeds it.
    pub deadline: Option<Instant>,
}

/// How the legacy snapshot of a moved host fared in one refresh (§ 7.8.4); its own unit, never failing the chain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LegacyRefresh {
    /// The host is not moved off a legacy seed, so no legacy refresh ran.
    #[default]
    NotApplicable,
    /// The seed's legacy snapshot was refreshed.
    Refreshed,
    /// The legacy refresh failed; the message is the rendered error chain.
    Failed(String),
}

/// A layer whose version annotation is lower than the previous pointer recorded for it (§ 12.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downgrade {
    /// The layer's reference.
    pub reference: String,
    /// The version the previous pointer recorded.
    pub previous_version: String,
    /// The version the refresh resolved.
    pub version: String,
}

/// What one refresh did, for `ocx config update` reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshOutcome {
    /// The refresh committed a new pointer.
    pub committed: bool,
    /// The tick found the lock held and skipped.
    pub skipped: bool,
    /// The host is seeded with a legacy package and has not moved: the legacy update (today's code path) is the
    /// caller's, this refresh only evaluated the successor offer.
    pub legacy_seed: bool,
    /// The successor offer the refresh evaluated, when it fetched the document naming one.
    pub successor: Option<SuccessorOffer>,
    /// Layers followed to a lower version.
    pub downgrades: Vec<Downgrade>,
    /// The legacy snapshot refresh of a moved host.
    pub legacy_refresh: LegacyRefresh,
    /// Warnings raised by the refresh (lower version followed, rule-source sync failures, truncated successors).
    pub warnings: Vec<String>,
}

/// `ocx config upgrade` without or with `--revert`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeMode {
    /// Move to the offered successor.
    Move,
    /// Forget the recorded move.
    Revert,
}

/// The result of `ocx config upgrade` (§ 7.8.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpgradeOutcome {
    /// The chain moved to `root`.
    Moved {
        /// The new root.
        root: String,
    },
    /// The recorded move was forgotten.
    Reverted,
    /// No move was recorded.
    NotMoved,
    /// Only blocked candidates (exits 82 at the command).
    Blocked {
        /// The first blocked candidate.
        source: String,
        /// The layer of that candidate's chain that failed its gate.
        layer: String,
        /// The gate's typed refusal.
        refusal: GateRefusal,
    },
    /// No successor named or readable.
    None(SuccessorOffer),
}

/// The read-only report of `config update --check` and `config upgrade --check`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckOutcome {
    /// The successor offer; absent when the host has no managed seed.
    pub successor: Option<SuccessorOffer>,
    /// The signers of the candidate root, absent when unverified.
    pub verified_by: Vec<String>,
}

/// The successor of § 7.8.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuccessorOffer {
    /// The first candidate that passed.
    Offered {
        /// The candidate's reference.
        source: String,
        /// Why it was chosen.
        reason: String,
    },
    /// Every candidate failed `requires`.
    Blocked {
        /// The first blocked candidate.
        source: String,
        /// The layer of that candidate's chain that failed its gate.
        layer: String,
        /// The gate's typed refusal.
        refusal: GateRefusal,
    },
    /// Named candidates, none readable.
    Unreadable {
        /// The typed failure of the first candidate that failed, in list order.
        cause: SuccessorCause,
    },
    /// No successor named.
    None,
}

/// The typed error behind an unreadable successor offer.
///
/// `crate::Error` is not `Clone`, so the offer shares it. `source()` returns the inner error, so a chain walk
/// reaches its declared exit code.
#[derive(Debug, Clone)]
pub struct SuccessorCause {
    candidate: String,
    error: std::sync::Arc<crate::Error>,
}

impl SuccessorCause {
    /// Wraps the failure of the successor candidate `candidate`.
    #[must_use]
    pub fn new(candidate: impl Into<String>, error: crate::Error) -> Self {
        Self {
            candidate: candidate.into(),
            error: std::sync::Arc::new(error),
        }
    }
}

impl std::ops::Deref for SuccessorCause {
    type Target = crate::Error;

    fn deref(&self) -> &crate::Error {
        &self.error
    }
}

impl PartialEq for SuccessorCause {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.error, &other.error)
    }
}

impl Eq for SuccessorCause {}

// A prefix, not the inner text: `source()` returns the inner error, so a `{:#}` walk already prints it once.
impl std::fmt::Display for SuccessorCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the successor '{}' could not be read", self.candidate)
    }
}

impl std::error::Error for SuccessorCause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.error)
    }
}

/// The words for a blocked candidate, for example `needs ocx >=0.8.0`.
#[must_use]
pub fn blocked_reason(layer: &str, refusal: &GateRefusal) -> String {
    match refusal {
        GateRefusal::Unmet { requirement, .. } => format!("needs ocx {requirement}"),
        other => format!("'{layer}' {other}"),
    }
}

/// What a refresh's rule-source sync reports (§ 7.9 step 7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleSourceSyncReport {
    /// One line per source that could not be synced; the last pin of each stays.
    pub failed_sources: Vec<(String, String)>,
}

/// Syncs rule sources after a refresh commit. A trait object so `refresh_chain` is testable with a fake; the real
/// implementation delegates to `patch_sync::sync` (plan DP-16).
pub trait RuleSourceSync: Send + Sync {
    /// Best effort: a failure is a warning, never a rollback of the commit.
    fn sync<'a>(&'a self) -> Pin<Box<dyn Future<Output = crate::Result<RuleSourceSyncReport>> + Send + 'a>>;
}

/// The tick's rule-source sync: the tick never contacts rule sources, `ocx patch sync` and `config update` do.
pub(crate) struct NoRuleSourceSync;

impl RuleSourceSync for NoRuleSourceSync {
    fn sync<'a>(&'a self) -> Pin<Box<dyn Future<Output = crate::Result<RuleSourceSyncReport>> + Send + 'a>> {
        Box::pin(async { Ok(RuleSourceSyncReport::default()) })
    }
}

/// Where a refresh sends the chain.
enum Target {
    /// The stored root, or the seed on a host that has not moved.
    Follow,
    /// The accepted successor becomes the root and the host is recorded as moved.
    Move(String),
    /// A directly seeded host forgets its move: the seed is the root again.
    Seed,
}

/// A successor offer plus what `check` and the refresh report about it.
struct Evaluated {
    offer: SuccessorOffer,
    /// The signers of the offered candidate's root.
    verified_by: Vec<String>,
    warnings: Vec<String>,
}

/// The successor list of a root document and the policy it can delegate with.
struct RootSuccessors {
    sources: Vec<String>,
    /// More entries than a reader keeps.
    truncated: bool,
    /// The root's own config; its `[[trust.policy]]` names its successors.
    delegator: Option<Config>,
}

impl PackageManager {
    /// Refreshes the chain under the `config-chain` lock (§ 7.9). Neither this nor [`Self::upgrade`] calls the other.
    ///
    /// # Errors
    ///
    /// The first failure of steps 1 to 5; nothing is written to `state/config-chain/` before the commit, so the
    /// previous chain stays. A rule-source sync failure never fails the refresh.
    pub async fn refresh_chain(
        &self,
        request: RefreshRequest,
        rule_sources: &dyn RuleSourceSync,
    ) -> crate::Result<RefreshOutcome> {
        let timeout = request
            .deadline
            .map_or(LOCK_WAIT, |deadline| deadline.saturating_duration_since(Instant::now()));
        let lock = match self.lock_chain(timeout).await {
            Ok(lock) => lock,
            // A tick that cannot get the lock in its remaining time yields to the refresh that holds it.
            Err(error) if request.deadline.is_some() && error.cause.kind() == std::io::ErrorKind::TimedOut => {
                return Ok(RefreshOutcome {
                    skipped: true,
                    ..RefreshOutcome::default()
                });
            }
            Err(error) => return Err(error.into()),
        };
        let result = self.refresh_locked(&lock, &request).await;
        drop(lock);
        let mut outcome = result?;
        self.sync_rule_sources(&mut outcome, rule_sources).await;
        Ok(outcome)
    }

    /// `ocx config upgrade [--revert]`; takes the chain lock itself.
    ///
    /// # Errors
    ///
    /// The refresh's own failures when the move is performed.
    pub async fn upgrade(&self, mode: UpgradeMode, rule_sources: &dyn RuleSourceSync) -> crate::Result<UpgradeOutcome> {
        let Some(host) = self.chain_host() else {
            return Ok(match mode {
                UpgradeMode::Move => UpgradeOutcome::None(SuccessorOffer::None),
                UpgradeMode::Revert => UpgradeOutcome::NotMoved,
            });
        };
        let lock = self.lock_chain(LOCK_WAIT).await?;
        let paths = self.chain_paths();
        let seed = host.seed.source.to_string();
        let state = read_pointer_lenient(&paths, &seed).await;

        let request = RefreshRequest::default();
        let mut outcome = match mode {
            UpgradeMode::Revert => {
                let Some(state) = state.filter(|state| state.moved) else {
                    return Ok(UpgradeOutcome::NotMoved);
                };
                if state.seed_config_digest.is_some() {
                    // A directly seeded host reads its own chain again; a failure changes nothing.
                    self.refresh_locked_to(&lock, &request, Target::Seed).await?
                } else {
                    // Pointer first: with it gone the legacy snapshot is live again, the documents are litter.
                    let remove_paths = paths.clone();
                    run_blocking(move || remove_chain(&remove_paths)).await?;
                    drop(lock);
                    return Ok(UpgradeOutcome::Reverted);
                }
            }
            UpgradeMode::Move => {
                let root = ChainRoot {
                    reference: state
                        .as_ref()
                        .filter(|state| state.moved)
                        .map_or_else(|| seed.clone(), |state| state.root.clone()),
                    moved: state.as_ref().is_some_and(|state| state.moved),
                };
                let evaluated = self.evaluate(&root, None).await?;
                match evaluated.offer {
                    SuccessorOffer::Offered { source, .. } => {
                        let mut outcome = self
                            .refresh_locked_to(&lock, &request, Target::Move(source.clone()))
                            .await?;
                        outcome.warnings.extend(evaluated.warnings);
                        drop(lock);
                        self.sync_rule_sources(&mut outcome, rule_sources).await;
                        return Ok(UpgradeOutcome::Moved { root: source });
                    }
                    SuccessorOffer::Blocked { source, layer, refusal } => {
                        return Ok(UpgradeOutcome::Blocked { source, layer, refusal });
                    }
                    offer => return Ok(UpgradeOutcome::None(offer)),
                }
            }
        };
        drop(lock);
        self.sync_rule_sources(&mut outcome, rule_sources).await;
        Ok(UpgradeOutcome::Reverted)
    }

    /// `ocx config setup` on a `config.v2` reference (§ 7.8, the setup row): seeds the chain rooted at `seed` and
    /// returns the root document's manifest digest; `None` when `seed` is not a document, so the legacy fetch runs.
    ///
    /// A failed probe (offline, unreachable, absent) is also `None`: the legacy path reports its own error.
    ///
    /// # Errors
    ///
    /// The refresh's own failures once the seed is known to be a document; nothing is written before the commit.
    pub async fn adopt_document_seed(
        &self,
        seed: ResolvedManagedConfig,
        trust: TrustInputs,
        running_version: String,
    ) -> crate::Result<Option<Digest>> {
        let seeded = self.clone().with_chain_host(Some(ChainHost {
            seed,
            trust,
            running_version,
        }));
        let (Some(host), Some(client)) = (seeded.chain_host(), seeded.managed_config_client()) else {
            return Ok(None);
        };
        let reference = host.seed.source.to_string();
        match seeded.seed_is_document(client, &reference, None).await {
            Ok(true) => {}
            // An artifact that declares itself a config document answers for its own defect; the legacy fetch
            // would only report its missing tar+gzip layer.
            Err(error) if is_document_refusal(&error) && declares_config_document(client, &reference).await => {
                return Err(error);
            }
            _ => return Ok(None),
        }
        seeded
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await?;
        let stored = seeded.read_stored(&seeded.chain_paths(), &reference).await;
        Ok(stored.and_then(|stored| {
            stored
                .state
                .config_layers
                .last()
                .map(|layer| layer.manifest_digest.clone())
        }))
    }

    /// Takes no lock and writes nothing: `config update --check`, `config upgrade --check`.
    ///
    /// # Errors
    ///
    /// [`crate::Error::OfflineMode`] without a client; a failure reading the root document.
    pub async fn check_chain(&self) -> crate::Result<CheckOutcome> {
        let Some(host) = self.chain_host() else {
            return Ok(CheckOutcome::default());
        };
        let seed = host.seed.source.to_string();
        // The pointer is read as `upgrade` reads it: a damaged or newer one counts as none, so the check and the move
        // evaluate the same root.
        let state = read_pointer_lenient(&self.chain_paths(), &seed).await;
        let root = ChainRoot {
            reference: state
                .as_ref()
                .filter(|state| state.moved)
                .map_or_else(|| seed.clone(), |state| state.root.clone()),
            moved: state.is_some_and(|state| state.moved),
        };
        let evaluated = self.evaluate(&root, None).await?;
        Ok(CheckOutcome {
            successor: Some(evaluated.offer),
            verified_by: evaluated.verified_by,
        })
    }

    /// The body of § 7.9 under a held lock; `refresh_chain` and `upgrade` call it.
    async fn refresh_locked(&self, lock: &LockedFile, request: &RefreshRequest) -> crate::Result<RefreshOutcome> {
        self.refresh_locked_to(lock, request, Target::Follow).await
    }

    /// Read-only (§ 7.8.2): the offer the tick's `notify` posture reports.
    pub(super) async fn evaluate_successor(
        &self,
        root: &ChainRoot,
        deadline: Option<Instant>,
    ) -> crate::Result<SuccessorOffer> {
        Ok(self.evaluate(root, deadline).await?.offer)
    }

    /// Whether a pointer for the effective seed is stored and every document it names reads back.
    pub(super) async fn chain_usable(&self) -> bool {
        let Some(host) = self.chain_host() else {
            return false;
        };
        self.read_stored(&self.chain_paths(), &host.seed.source.to_string())
            .await
            .is_some()
    }

    fn chain_paths(&self) -> ChainPaths {
        ChainPaths::for_home(self.file_structure.root())
    }

    /// The root document digest of the stored chain seeded by `seed`: how a host adopted by a `config.v2`
    /// seed shows it is adopted, since it has no legacy snapshot. `None` without a usable chain for `seed`.
    pub async fn adopted_chain_digest(&self, seed: &str) -> Option<Digest> {
        let stored = self.read_stored(&self.chain_paths(), seed).await?;
        stored
            .state
            .config_layers
            .last()
            .map(|layer| layer.manifest_digest.clone())
    }

    async fn lock_chain(&self, timeout: Duration) -> Result<LockedFile, ocx_util::error::FileError> {
        let paths = self.chain_paths();
        ocx_util::fs::lock_scoped(&self.file_structure.locks, "config-chain", paths.root(), "", timeout).await
    }

    /// Step 7: best effort, after the commit and the lock.
    async fn sync_rule_sources(&self, outcome: &mut RefreshOutcome, rule_sources: &dyn RuleSourceSync) {
        if !outcome.committed {
            return;
        }
        if self.is_offline() || self.patch_snapshot().is_some() {
            log::debug!("config chain refresh: rule-source sync skipped (offline or under a patch snapshot)");
            return;
        }
        match rule_sources.sync().await {
            Ok(report) => {
                for (source, reason) in report.failed_sources {
                    let line = format!("rule source '{source}' was not synced; its last pin stays: {reason}");
                    log::warn!("{line}");
                    outcome.warnings.push(line);
                }
            }
            Err(error) => {
                let line = format!(
                    "rule sources were not synced; their last pins stay: {}",
                    ocx_util::error::render_chain(&error)
                );
                log::warn!("{line}");
                outcome.warnings.push(line);
            }
        }
    }

    /// Steps 1 to 6 of § 7.9.
    async fn refresh_locked_to(
        &self,
        _lock: &LockedFile,
        request: &RefreshRequest,
        target: Target,
    ) -> crate::Result<RefreshOutcome> {
        let Some(host) = self.chain_host() else {
            return Ok(RefreshOutcome::default());
        };
        let client = self.managed_config_client().ok_or(crate::Error::OfflineMode)?;
        let paths = self.chain_paths();
        let seed_text = host.seed.source.to_string();
        let stored = self.read_stored(&paths, &seed_text).await;

        // The cold probe's document is handed to the graph fetch, so the seed is requested once.
        let mut probed: Option<ocx_oci::client::FetchedDocument> = None;
        let direct_seed = match &stored {
            Some(stored) if stored.state.moved => stored.state.seed_config_digest.is_some(),
            // A pointer of an unmoved host is only ever written for a seed that is itself a document.
            Some(_) => true,
            None => match self.fetch_single(client, &seed_text, request.deadline).await {
                Ok(Some(document)) => {
                    probed = Some(document);
                    true
                }
                // Absent is a legacy-path verdict here; the legacy path reports the missing reference.
                _ => false,
            },
        };
        let (root, moved) = match &target {
            Target::Move(source) => (source.clone(), true),
            Target::Seed => (seed_text.clone(), false),
            Target::Follow => match stored.as_ref().filter(|stored| stored.state.moved) {
                Some(stored) => (stored.state.root.clone(), true),
                None => (seed_text.clone(), false),
            },
        };

        let mut outcome = RefreshOutcome::default();
        if !direct_seed && !moved {
            // Today's legacy update is the caller's; the offer reads the payload a fetch returns.
            outcome.legacy_seed = true;
            let evaluated = self
                .evaluate(
                    &ChainRoot {
                        reference: root,
                        moved: false,
                    },
                    request.deadline,
                )
                .await?;
            outcome.warnings.extend(evaluated.warnings);
            outcome.successor = Some(evaluated.offer);
            return Ok(outcome);
        }

        // Step 2: a moved host keeps its seed's policy for the root, and its legacy snapshot current.
        let mut seed_config: Option<Config> = None;
        let mut seed_document: Option<(Digest, Vec<u8>)> = None;
        if moved && direct_seed {
            seed_document = self
                .seed_document(client, &seed_text, stored.as_ref(), request.deadline)
                .await;
            if let Some((_, bytes)) = &seed_document {
                seed_config = parse_config_document(bytes, DocumentOrigin::Chain)
                    .ok()
                    .map(|document| document.config);
            }
        } else if moved {
            match self.update_managed_config(&host.seed, None).await {
                Ok(_) => outcome.legacy_refresh = LegacyRefresh::Refreshed,
                Err(error) => {
                    let line = ocx_util::error::render_chain(&error);
                    log::warn!("the legacy configuration of the seed was not refreshed: {line}");
                    outcome.legacy_refresh = LegacyRefresh::Failed(line);
                }
            }
            seed_config = self.legacy_snapshot_config(host).await;
        }

        // Steps 3 and 4: nothing below writes to `state/config-chain/`.
        let fetch = request
            .version
            .as_deref()
            .map_or_else(|| root.clone(), |version| versioned(&root, version));
        let seeded = super::config_graph::GraphSeed {
            prefetched: probed.as_ref().map(|document| (seed_text.as_str(), document)),
            stored: stored.as_ref().map_or(&[], |stored| stored.documents.as_slice()),
            budget: None,
        };
        let mut graph = self.fetch_graph_seeded(&fetch, request.deadline, &seeded).await?;
        resolve_replaced_digests(client, &mut graph).await;
        gate_graph(host, &graph)?;
        let verified = self.verify_graph(host, &graph, seed_config.as_ref()).await?;

        // Step 5.
        let layers = layer_states(&graph, &verified);
        outcome.downgrades = downgrades(stored.as_ref(), &layers);
        for downgrade in &outcome.downgrades {
            let line = format!(
                "'{}' moved from {} to {}",
                downgrade.reference, downgrade.previous_version, downgrade.version
            );
            log::warn!("{line}");
            outcome.warnings.push(line);
        }
        // What the move would offer a later successor to load against: the seed's document when it is one.
        let offer_seed = match &seed_document {
            Some(document) => Some(document.clone()),
            None if !moved && direct_seed => graph
                .resolution
                .layers
                .last()
                .and_then(|layer| document_of(&graph, &layer.digest))
                .map(|document| (document.config_digest.clone(), document.bytes.clone())),
            None => None,
        };
        let candidate = chain_candidate(
            host,
            ChainCandidate {
                root,
                root_version: request.version.clone(),
                moved,
                resolved_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            },
            layers,
            &graph,
            seed_document,
        );
        let mut keep: BTreeSet<Digest> = candidate.documents.iter().map(|(digest, _)| digest.clone()).collect();
        keep.extend(
            stored
                .iter()
                .flat_map(|stored| stored.documents.iter().map(|(digest, _)| digest.clone())),
        );
        // A chain this host would refuse at load must not become the live one: the fix could never arrive.
        if let Some(error) = load_refusal(host, &candidate) {
            return Err(error.into());
        }
        let StoredChain { state, documents } = candidate;
        let root_successors = graph
            .resolution
            .layers
            .last()
            .and_then(|layer| document_of(&graph, &layer.digest))
            .map(|document| successors_of_bytes(&document.bytes));
        commit(paths, documents, state, keep).await?;
        outcome.committed = true;

        // The offer reads the fetched root, never the persisted copy, and never fails a committed refresh.
        if let Some(root_successors) = root_successors {
            let evaluated = match self
                .offer_from(host, &root_successors, offer_seed.as_ref(), request.deadline)
                .await
            {
                Ok(evaluated) => evaluated,
                Err(error) => Evaluated {
                    offer: SuccessorOffer::Unreadable {
                        cause: SuccessorCause::new(root_successors.sources.join(", "), error),
                    },
                    verified_by: Vec::new(),
                    warnings: Vec::new(),
                },
            };
            outcome.warnings.extend(evaluated.warnings);
            outcome.successor = Some(evaluated.offer);
        }
        Ok(outcome)
    }

    /// The pointer and its documents when they belong to the effective seed; any other state is "no chain".
    async fn read_stored(&self, paths: &ChainPaths, seed: &str) -> Option<StoredChain> {
        let paths = paths.clone();
        let stored = tokio::task::spawn_blocking(move || read_chain(&paths)).await.ok()?;
        stored.ok().flatten().filter(|stored| stored.state.seed == seed)
    }

    /// The legacy snapshot's payload as a config, for the seed's delegated policy.
    async fn legacy_snapshot_config(&self, host: &ChainHost) -> Option<Config> {
        let snapshot =
            ocx_config::managed_config::read_managed_config_snapshot(&self.file_structure.state.managed_config())
                .await?;
        if !ocx_config::managed::snapshot_matches_source(&snapshot, &host.seed.source) {
            return None;
        }
        parse_config_document(snapshot.config.as_bytes(), DocumentOrigin::LegacyPayload)
            .ok()
            .map(|document| document.config)
    }

    /// Whether `reference` is a `config.v2` document (as opposed to a legacy package).
    async fn seed_is_document(
        &self,
        client: &ocx_oci::Client,
        reference: &str,
        deadline: Option<Instant>,
    ) -> crate::Result<bool> {
        match self.fetch_single(client, reference, deadline).await {
            Ok(Some(_)) => Ok(true),
            Ok(None) => Err(DocumentError::NotFound {
                reference: reference.to_owned(),
            }
            .into()),
            Err(error @ crate::Error::Document(DocumentError::ArtifactUnexpected { .. })) => {
                if declares_config_document(client, reference).await {
                    Err(error)
                } else {
                    Ok(false)
                }
            }
            Err(error) => Err(error),
        }
    }

    /// One document, fetched as written from the host-local view.
    async fn fetch_single(
        &self,
        client: &ocx_oci::Client,
        reference: &str,
        deadline: Option<Instant>,
    ) -> crate::Result<Option<FetchedDocument>> {
        let identifier = identifier_of(reference)?;
        let limits = DocumentLimits {
            max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
            max_document_bytes: MAX_DOCUMENT_BYTES as u64,
            max_annotations: DocumentLimits::MAX_ANNOTATIONS,
        };
        let read = client.fetch_document(&identifier, DocumentKind::Config, ReadAddressing::Mirrored, &limits);
        let result = match deadline {
            None => read.await,
            Some(deadline) => tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), read)
                .await
                .unwrap_or_else(|_| {
                    Err(ClientError::RegistryTransient(
                        format!("deadline reached fetching '{reference}'").into(),
                    ))
                }),
        };
        result.map_err(|error| match error {
            ClientError::UnexpectedManifestType
            | ClientError::UnexpectedArtifactType { .. }
            | ClientError::UnexpectedLayerMediaType { .. }
            | ClientError::WrongLayerCount { .. }
            | ClientError::InvalidManifest(_) => DocumentError::ArtifactUnexpected {
                reference: reference.to_owned(),
                detail: error.to_string(),
            }
            .into(),
            other => other.into(),
        })
    }

    /// § 7.8.2 for the successors a root names: fetched from the registry, never from a persisted snapshot.
    async fn evaluate(&self, root: &ChainRoot, deadline: Option<Instant>) -> crate::Result<Evaluated> {
        let Some(host) = self.chain_host() else {
            return Ok(Evaluated {
                offer: SuccessorOffer::None,
                verified_by: Vec::new(),
                warnings: Vec::new(),
            });
        };
        let client = self.managed_config_client().ok_or(crate::Error::OfflineMode)?;
        let stored = self
            .read_stored(&self.chain_paths(), &host.seed.source.to_string())
            .await;
        let mut seed_document: Option<(Digest, Vec<u8>)> = None;
        let successors = match self.fetch_single(client, &root.reference, deadline).await {
            Ok(Some(document)) => {
                // An unmoved directly seeded host's root is its seed document.
                if !root.moved {
                    seed_document = Some((document.document_digest.clone(), document.document_bytes.clone()));
                }
                successors_of_bytes(&document.document_bytes)
            }
            Ok(None) => {
                return Err(DocumentError::NotFound {
                    reference: root.reference.clone(),
                }
                .into());
            }
            Err(crate::Error::Document(DocumentError::ArtifactUnexpected { .. })) => {
                // A legacy package: its payload names successors in today's flat `config.toml`.
                let identifier = identifier_of(&root.reference)?;
                match ocx_config::managed_config::fetch_managed_config(client, &identifier).await {
                    Ok(Some(fetched)) => successors_of_bytes_as(&fetched.config_text, DocumentOrigin::LegacyPayload),
                    Ok(None) => {
                        return Err(DocumentError::NotFound {
                            reference: root.reference.clone(),
                        }
                        .into());
                    }
                    // The root is read by the plain update too; an unreadable payload fails with its cause.
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error),
        };
        let direct_seed = stored
            .as_ref()
            .is_some_and(|stored| stored.state.moved && stored.state.seed_config_digest.is_some());
        if root.moved && direct_seed {
            seed_document = self
                .seed_document(client, &host.seed.source.to_string(), stored.as_ref(), deadline)
                .await;
        }
        self.offer_from(host, &successors, seed_document.as_ref(), deadline)
            .await
    }

    /// A directly seeded host's own document: fetched as written, else the copy the chain stored.
    async fn seed_document(
        &self,
        client: &ocx_oci::Client,
        seed: &str,
        stored: Option<&StoredChain>,
        deadline: Option<Instant>,
    ) -> Option<(Digest, Vec<u8>)> {
        match self.fetch_single(client, seed, deadline).await {
            Ok(Some(document)) => Some((document.document_digest, document.document_bytes)),
            Ok(None) | Err(_) => stored.and_then(|stored| {
                let digest = stored.state.seed_config_digest.as_ref()?;
                stored
                    .documents
                    .iter()
                    .find(|(stored_digest, _)| stored_digest == digest)
                    .cloned()
            }),
        }
    }

    /// Fetches, gates and verifies each candidate in order; the first that passes is offered.
    async fn offer_from(
        &self,
        host: &ChainHost,
        successors: &RootSuccessors,
        seed_document: Option<&(Digest, Vec<u8>)>,
        deadline: Option<Instant>,
    ) -> crate::Result<Evaluated> {
        let mut warnings = Vec::new();
        if successors.truncated {
            warnings.push(format!(
                "the configuration names more than {MAX_SUCCESSORS} successors; only the first {MAX_SUCCESSORS} are read"
            ));
        }
        if successors.sources.is_empty() {
            return Ok(Evaluated {
                offer: SuccessorOffer::None,
                verified_by: Vec::new(),
                warnings,
            });
        }

        let fetched = std::sync::atomic::AtomicUsize::new(0);
        let mut blocked: Option<(String, String, GateRefusal)> = None;
        let mut first_failure: Option<(String, crate::Error)> = None;
        for source in &successors.sources {
            if fetched.load(std::sync::atomic::Ordering::Relaxed) >= OFFER_DOCUMENT_BUDGET {
                first_failure.get_or_insert_with(|| {
                    (
                        source.clone(),
                        DocumentError::ArtifactUnexpected {
                            reference: source.clone(),
                            detail: "the offer reached its document budget".to_owned(),
                        }
                        .into(),
                    )
                });
                break;
            }
            let seed = GraphSeed {
                budget: Some((&fetched, OFFER_DOCUMENT_BUDGET)),
                ..GraphSeed::default()
            };
            let graph = match self.fetch_graph_seeded(source, deadline, &seed).await {
                Ok(graph) => graph,
                Err(error) => {
                    first_failure.get_or_insert((source.clone(), error));
                    continue;
                }
            };
            if let Err((layer, refusal)) = gate_graph_refusal(host, &graph) {
                blocked.get_or_insert_with(|| (source.clone(), layer, refusal));
                continue;
            }
            match self.verify_graph(host, &graph, successors.delegator.as_ref()).await {
                Ok(verified) => {
                    // The host-load check refresh runs: a candidate the load would refuse is never advertised.
                    if let Some(error) = offer_load_refusal(host, source, &graph, &verified, seed_document.cloned()) {
                        first_failure.get_or_insert((source.clone(), crate::Error::from(error)));
                        continue;
                    }
                    return Ok(Evaluated {
                        offer: SuccessorOffer::Offered {
                            source: source.clone(),
                            reason: "the chain is applicable to this ocx and passed verification".to_owned(),
                        },
                        verified_by: verified.last().cloned().flatten().unwrap_or_default(),
                        warnings,
                    });
                }
                Err(error) => {
                    first_failure.get_or_insert((source.clone(), error));
                }
            }
        }
        let offer = match blocked {
            Some((source, layer, refusal)) => SuccessorOffer::Blocked { source, layer, refusal },
            None => {
                // Every named candidate was offered, blocked or failed, so a failure exists once none was blocked.
                let (candidate, error) = first_failure.unwrap_or_else(|| {
                    let candidates = successors.sources.join(", ");
                    let error = DocumentError::ArtifactUnexpected {
                        reference: candidates.clone(),
                        detail: "no candidate could be read".to_owned(),
                    };
                    (candidates, error.into())
                });
                SuccessorOffer::Unreadable {
                    cause: SuccessorCause::new(candidate, error),
                }
            }
        };
        Ok(Evaluated {
            offer,
            verified_by: Vec::new(),
            warnings,
        })
    }

    /// § 7.11.3, top-down: each layer is decided under the host-local view plus the policy of the documents that
    /// name it, whatever the delegator's own signature state.
    ///
    /// Returns `verified_by` per layer in load order.
    async fn verify_graph(
        &self,
        host: &ChainHost,
        graph: &FetchedGraph,
        delegator: Option<&Config>,
    ) -> crate::Result<Vec<Option<Vec<String>>>> {
        let layers = &graph.resolution.layers;
        let mut parsed = Vec::with_capacity(layers.len());
        let mut extends = Vec::with_capacity(layers.len());
        for layer in layers {
            let document = document_of(graph, &layer.digest).ok_or_else(|| DocumentError::ArtifactUnexpected {
                reference: layer.reference.clone(),
                detail: "the resolved layer has no fetched document".to_owned(),
            })?;
            let document = parse_config_document(&document.bytes, DocumentOrigin::Chain)
                .map_err(|error| crate::Error::from(Box::new(error)))?;
            extends.push(
                document
                    .header
                    .extends
                    .iter()
                    .filter_map(|entry| repository_key(entry))
                    .collect::<Vec<_>>(),
            );
            parsed.push(document.config);
        }

        let root_index = layers.len().saturating_sub(1);
        let mut verified: Vec<Option<Vec<String>>> = vec![None; layers.len()];
        // Reverse post-order lists every document before the bases it names.
        for index in (0..layers.len()).rev() {
            let layer = &layers[index];
            let Some(target) = repository_key(&layer.reference) else {
                continue;
            };
            let mut delegations = Delegations::default();
            let registry = target
                .as_str()
                .split_once('/')
                .map_or(target.as_str(), |(registry, _)| registry);
            if index == root_index
                && let Some(config) = delegator
            {
                delegations
                    .policies
                    .extend(config.trust_policies().iter().map(|policy| DelegatedPolicy {
                        policy: policy.clone(),
                        delegator: layer.digest.clone(),
                    }));
                delegations.required |=
                    config.signature_requirement(registry) == ocx_config::SignatureRequirement::Required;
            }
            for parent in (index + 1)..layers.len() {
                if !extends[parent].contains(&target) {
                    continue;
                }
                delegations
                    .policies
                    .extend(parsed[parent].trust_policies().iter().map(|policy| DelegatedPolicy {
                        policy: policy.clone(),
                        delegator: layers[parent].digest.clone(),
                    }));
                delegations.required |=
                    parsed[parent].signature_requirement(registry) == ocx_config::SignatureRequirement::Required;
            }
            let decision = decide(&target, &host.trust, &delegations);
            let subject = PinnedPackageRef::pin(
                &PackageRef::parse(&layer.reference).map_err(|error| DocumentError::ArtifactUnexpected {
                    reference: layer.reference.clone(),
                    detail: error.to_string(),
                })?,
                layer.digest.clone(),
            );
            verified[index] = self
                .verify_document(&subject, &decision, ReferrerSource::default())
                .await?
                .map(|by| by.0);
        }
        Ok(verified)
    }
}

/// The first layer whose `requires` this binary does not meet, as `(reference, refusal)`.
fn gate_graph_refusal(host: &ChainHost, graph: &FetchedGraph) -> Result<(), (String, GateRefusal)> {
    let gate = OcxRequiresGate::new(&host.running_version);
    for layer in &graph.resolution.layers {
        let Some(document) = document_of(graph, &layer.digest) else {
            continue;
        };
        // A header the pre-pass cannot read was already refused when it was fetched.
        let Ok(header) = read_header(&document.bytes, DocumentOrigin::Chain) else {
            continue;
        };
        if let Some(requires) = header.requires
            && let Err(refusal) = gate.check(&requires)
        {
            return Err((layer.reference.clone(), refusal));
        }
    }
    Ok(())
}

/// [`gate_graph_refusal`] as the refresh's failure (82 `config_requires_newer_ocx`).
fn gate_graph(host: &ChainHost, graph: &FetchedGraph) -> crate::Result<()> {
    gate_graph_refusal(host, graph).map_err(|(reference, refusal)| {
        DocumentError::RequiresNewerOcx(ManagedConfigError::RequiresNewerOcx { reference, refusal }).into()
    })
}

fn document_of<'a>(graph: &'a FetchedGraph, digest: &Digest) -> Option<&'a super::config_graph::FetchedDocument> {
    graph
        .documents
        .values()
        .find(|document| document.manifest_digest == *digest)
}

/// The `[[successor]]` sources of a chain document, as written.
fn successors_of_bytes(bytes: &[u8]) -> RootSuccessors {
    successors_of_bytes_as(&String::from_utf8_lossy(bytes), DocumentOrigin::Chain)
}

fn successors_of_bytes_as(text: &str, origin: DocumentOrigin) -> RootSuccessors {
    // A legacy payload's header keys are ignored by the typed read, so its `[[successor]]` is read as a chain header.
    let header = read_header(text.as_bytes(), DocumentOrigin::Chain);
    let truncated = text
        .parse::<toml::Table>()
        .ok()
        .and_then(|table| table.get("successor").and_then(toml::Value::as_array).map(Vec::len))
        .is_some_and(|count| count > MAX_SUCCESSORS);
    let delegator = parse_config_document(text.as_bytes(), origin)
        .ok()
        .map(|document| document.config);
    match header {
        Ok(header) => RootSuccessors {
            sources: header.successors,
            truncated,
            delegator,
        },
        Err(error) => {
            log::debug!("a root document's successor list is unreadable: {error}");
            RootSuccessors {
                sources: Vec::new(),
                truncated: false,
                delegator,
            }
        }
    }
}

/// The pointer's state when it names this seed, readable even when a document it names is damaged.
async fn read_pointer_lenient(paths: &ChainPaths, seed: &str) -> Option<ChainState> {
    let path = paths.pointer();
    let text = tokio::fs::read_to_string(path).await.ok()?;
    let state: ChainState = toml::from_str(&text).ok()?;
    (state.format == ChainState::FORMAT && state.seed == seed).then_some(state)
}

/// A replaced tag entry is never fetched, so its digest costs one manifest HEAD; an unresolvable tag stays unknown.
async fn resolve_replaced_digests(client: &ocx_oci::client::Client, graph: &mut FetchedGraph) {
    for pin in &mut graph.resolution.pins {
        if pin.overridden_digest.is_some() {
            continue;
        }
        let Ok(identifier) = identifier_of(&pin.overridden) else {
            continue;
        };
        pin.overridden_digest = client
            .probe_manifest_digest_addressed(&identifier, ReadAddressing::Mirrored)
            .await
            .inspect_err(|error| log::debug!("the digest of replaced entry '{}' is unknown: {error}", pin.overridden))
            .ok()
            .flatten();
    }
}

/// The documents of `layers` in load order.
fn layer_documents(layers: &[ChainLayerState], graph: &FetchedGraph) -> Vec<(Digest, Vec<u8>)> {
    layers
        .iter()
        .filter_map(|layer| {
            graph
                .documents
                .values()
                .find(|document| document.config_digest == layer.config_digest)
                .map(|document| (document.config_digest.clone(), document.bytes.clone()))
        })
        .collect()
}

/// A chain this host would refuse at load must not become the live one, nor be offered: the fix could never arrive.
fn load_refusal(host: &ChainHost, candidate: &StoredChain) -> Option<DocumentError> {
    let refusal = ocx_config::loader::candidate_refusal(
        candidate,
        &host.seed,
        host.trust.local_config(),
        &OcxRequiresGate::new(&host.running_version),
    )?;
    Some(match refusal {
        ocx_config::loader::CandidateRefusal::Mirror(refusal) => DocumentError::MirrorRefused {
            reference: refusal.reference,
            key: refusal.key,
            source: refusal.error,
        },
        ocx_config::loader::CandidateRefusal::Unusable { reference, reason } => DocumentError::ArtifactUnexpected {
            reference,
            detail: format!("the chain would not load ({reason}); the previous configuration chain is kept"),
        },
    })
}

/// What a refresh varies in the chain it writes; the rest comes from the host and the fetched graph.
struct ChainCandidate {
    root: String,
    root_version: Option<String>,
    moved: bool,
    resolved_at: String,
}

/// The one builder of the chain a refresh writes and a successor offer checks: its layers and, for a moved
/// directly seeded host, the seed's own document.
fn chain_candidate(
    host: &ChainHost,
    candidate: ChainCandidate,
    layers: Vec<ChainLayerState>,
    graph: &FetchedGraph,
    seed_document: Option<(Digest, Vec<u8>)>,
) -> StoredChain {
    let mut documents = layer_documents(&layers, graph);
    let seed_config_digest = seed_document.as_ref().map(|(digest, _)| digest.clone());
    documents.extend(seed_document);
    StoredChain {
        state: ChainState {
            format: ChainState::FORMAT,
            written_by: host.running_version.clone(),
            resolved_at: candidate.resolved_at,
            seed: host.seed.source.to_string(),
            seed_digest: host.seed.source.digest(),
            root: candidate.root,
            root_version: candidate.root_version,
            moved: candidate.moved,
            seed_config_digest,
            config_layers: layers,
        },
        documents,
    }
}

/// The load check for a successor candidate: the chain the move to `source` would write.
fn offer_load_refusal(
    host: &ChainHost,
    source: &str,
    graph: &FetchedGraph,
    verified: &[Option<Vec<String>>],
    seed_document: Option<(Digest, Vec<u8>)>,
) -> Option<DocumentError> {
    let candidate = chain_candidate(
        host,
        ChainCandidate {
            root: source.to_owned(),
            root_version: None,
            moved: true,
            resolved_at: String::new(),
        },
        layer_states(graph, verified),
        graph,
        seed_document,
    );
    load_refusal(host, &candidate)
}

fn layer_states(graph: &FetchedGraph, verified: &[Option<Vec<String>>]) -> Vec<ChainLayerState> {
    graph
        .resolution
        .layers
        .iter()
        .enumerate()
        .filter_map(|(index, layer)| {
            let document = document_of(graph, &layer.digest)?;
            let key = repository_key(&layer.reference);
            let pin = graph
                .resolution
                .pins
                .iter()
                .find(|pin| Some(&pin.repository) == key.as_ref() && pin.digest == layer.digest);
            let also_via = graph
                .resolution
                .deduplicated
                .iter()
                .find(|diamond| Some(&diamond.repository) == key.as_ref() && diamond.digest == layer.digest)
                .map(|diamond| diamond.paths.iter().skip(1).cloned().collect())
                .unwrap_or_default();
            Some(ChainLayerState {
                reference: layer.reference.clone(),
                pin_entry: layer.pin_entry.clone(),
                replaced_digest: pin.and_then(|pin| pin.overridden_digest.clone()),
                replaced_in: pin.map(|pin| pin.overridden_in.clone()),
                also_via,
                manifest_digest: document.manifest_digest.clone(),
                config_digest: document.config_digest.clone(),
                version: document.version.clone(),
                verified_by: verified.get(index).cloned().flatten(),
                first_path: layer.first_path.clone(),
                pinned_by: layer.pinned_by.clone(),
            })
        })
        .collect()
}

/// § 12.3: a lower version is followed; nothing is compared when either side is absent or not a version.
fn downgrades(previous: Option<&StoredChain>, layers: &[ChainLayerState]) -> Vec<Downgrade> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    layers
        .iter()
        .filter_map(|layer| {
            let before = previous
                .state
                .config_layers
                .iter()
                .find(|stored| stored.reference == layer.reference)?
                .version
                .clone()?;
            let now = layer.version.clone()?;
            let (old, new) = (parse_candidate(&before)?, parse_candidate(&now)?);
            (compare_stated(&new, &old) == std::cmp::Ordering::Less).then(|| Downgrade {
                reference: layer.reference.clone(),
                previous_version: before,
                version: now,
            })
        })
        .collect()
}

/// Step 5 and 6: documents first, then the pointer as the one publish, then a prune that keeps both generations.
async fn commit(
    paths: ChainPaths,
    documents: Vec<(Digest, Vec<u8>)>,
    state: ChainState,
    keep: BTreeSet<Digest>,
) -> crate::Result<()> {
    run_blocking(move || {
        write_documents(&paths, &documents)?;
        write_pointer(&paths, &state)?;
        prune_documents(&paths, &keep);
        Ok(())
    })
    .await
}

/// Writes every document the host lacks, each named by its digest; a stored copy that hashes is kept.
fn write_documents(paths: &ChainPaths, documents: &[(Digest, Vec<u8>)]) -> Result<(), ChainStateError> {
    for (digest, bytes) in documents {
        let intact =
            std::fs::read(paths.document(digest)).is_ok_and(|stored| digest.algorithm().hash(&stored) == *digest);
        if !intact {
            write_document(paths, digest, bytes)?;
        }
    }
    Ok(())
}

async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ChainStateError> + Send + 'static,
) -> crate::Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| crate::Error::InternalFile("state/config-chain".into(), std::io::Error::other(error)))?
        .map_err(|error| match error {
            ChainStateError::Io { path, source } => crate::Error::InternalFile(path, source),
            other => crate::Error::InternalFile("state/config-chain".into(), std::io::Error::other(other)),
        })
}

/// The root reference with its specifiers replaced by `version`: a tag, a digest or `tag@digest`.
fn versioned(root: &str, version: &str) -> String {
    let repository = root.split_once('@').map_or(root, |(head, _)| head);
    let (directory, last) = repository.rsplit_once('/').unwrap_or(("", repository));
    let name = last.split_once(':').map_or(last, |(name, _)| name);
    let base = if directory.is_empty() {
        name.to_owned()
    } else {
        format!("{directory}/{name}")
    };
    if Digest::try_from(version).is_ok() {
        format!("{base}@{version}")
    } else {
        format!("{base}:{version}")
    }
}

/// `registry/repository` of a reference as written, or `None` when it does not parse.
fn repository_key(reference: &str) -> Option<RepositoryKey> {
    let identifier = OciIdentifier::parse_target(reference, ocx_oci::DEFAULT_REGISTRY).ok()?;
    Some(RepositoryKey::new(format!(
        "{}/{}",
        identifier.registry(),
        identifier.repository()
    )))
}

/// A document reference is a location the config names, fetched as written and never routed.
fn identifier_of(reference: &str) -> crate::Result<OciIdentifier> {
    OciIdentifier::parse_target(reference, ocx_oci::DEFAULT_REGISTRY).map_err(|error| {
        DocumentError::ArtifactUnexpected {
            reference: reference.to_owned(),
            detail: error.to_string(),
        }
        .into()
    })
}
/// The refusals a document read raises for content of its own (caps, a malformed descriptor), as opposed to
/// transport or absence.
fn is_document_refusal(error: &crate::Error) -> bool {
    matches!(
        error,
        crate::Error::Document(DocumentError::ArtifactUnexpected { .. })
            | crate::Error::OciClient(ClientError::DocumentTooLarge { .. } | ClientError::DigestMismatch { .. })
    )
}

/// Whether the manifest at `reference` declares itself a `config.v2` document by `artifactType` or config media
/// type; a manifest that cannot be read declares nothing.
async fn declares_config_document(client: &ocx_oci::Client, reference: &str) -> bool {
    let Ok(identifier) = identifier_of(reference) else {
        return false;
    };
    let Ok(Some((_, _, ocx_oci::Manifest::Image(image)))) = client
        .fetch_manifest_raw_bytes_addressed(&identifier, ReadAddressing::Mirrored)
        .await
    else {
        return false;
    };
    let kind = DocumentKind::Config;
    image.artifact_type.as_deref() == Some(kind.artifact_type())
        || (image.artifact_type.is_none() && image.config.media_type == kind.document_media_type())
}

#[cfg(test)]
mod tests {
    use ocx_config::chain_state::read_pointer;
    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
    use ocx_oci::media_type::MEDIA_TYPE_OCI_IMAGE_MANIFEST;
    use ocx_oci::{Algorithm, Client, ImageManifest, Manifest};
    use ocx_store::file_structure::FileStructure;

    use super::super::document_trust::DocumentTrustError;
    use super::*;

    const RUNNING: &str = "0.7.0";

    struct FailingSync;

    impl RuleSourceSync for FailingSync {
        fn sync<'a>(&'a self) -> Pin<Box<dyn Future<Output = crate::Result<RuleSourceSyncReport>> + Send + 'a>> {
            Box::pin(async { Err(crate::Error::OfflineMode) })
        }
    }

    fn key(reference: &str) -> String {
        identifier_of(reference).unwrap().canonical_reference().to_string()
    }

    /// Seeds one config document with an optional version annotation; returns its config digest.
    fn seed(data: &StubTransportData, reference: &str, toml: &str, version: Option<&str>) -> Digest {
        let manifest = ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some(DocumentKind::Config.artifact_type().to_string()),
            config: ocx_oci::Descriptor {
                media_type: DocumentKind::Config.document_media_type().to_string(),
                digest: Algorithm::Sha256.hash(toml.as_bytes()).to_string(),
                size: toml.len() as i64,
                urls: None,
                artifact_type: None,
                annotations: None,
            },
            layers: vec![],
            annotations: version.map(|version| {
                std::collections::BTreeMap::from([(ocx_oci::annotations::VERSION.to_string(), version.to_string())])
            }),
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&Manifest::Image(manifest)).unwrap();
        let digest = Algorithm::Sha256.hash(&bytes);
        let config_digest = Algorithm::Sha256.hash(toml.as_bytes());
        let mut inner = data.write();
        inner.manifests.insert(key(reference), (bytes, digest.to_string()));
        inner.blobs.insert(config_digest.to_string(), toml.as_bytes().to_vec());
        config_digest
    }

    fn successor(sources: &[&str]) -> String {
        sources
            .iter()
            .map(|source| format!("[[successor]]\nsource = \"{source}\"\n"))
            .collect()
    }

    fn host_manager(data: &StubTransportData, seed_reference: &str) -> (tempfile::TempDir, PackageManager) {
        let dir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let local = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let index = ocx_index::Index::from_chained(local, vec![], ocx_index::ChainMode::Offline);
        let host = ChainHost {
            seed: ResolvedManagedConfig {
                source: identifier_of(seed_reference).unwrap(),
                required: false,
                refresh: ocx_config::refresh::RefreshPolicy::Apply,
                interval: Duration::ZERO,
                system_required: false,
            },
            trust: TrustInputs::from_local_config(Config::default()),
            running_version: RUNNING.to_owned(),
        };
        let client = Client::with_transport(Box::new(StubTransport::new(data.clone())));
        let manager = PackageManager::new(fs, index, Some(client.clone()), "example.com")
            .with_managed_config_client(Some(client))
            .with_chain_host(Some(host));
        (dir, manager)
    }

    fn pointer(manager: &PackageManager) -> Option<ChainState> {
        read_chain(&manager.chain_paths()).unwrap().map(|stored| stored.state)
    }

    #[tokio::test]
    async fn adopt_document_seed_commits_the_chain_and_returns_the_root_digest() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", Some("1.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/other:1");
        let resolved = manager.chain_host().unwrap().seed.clone();
        let resolved = ResolvedManagedConfig {
            source: identifier_of("example.com/root:1").unwrap(),
            ..resolved
        };
        let digest = manager
            .adopt_document_seed(
                resolved,
                TrustInputs::from_local_config(Config::default()),
                RUNNING.to_owned(),
            )
            .await
            .unwrap();
        let stored = read_chain(&manager.chain_paths()).unwrap().unwrap();
        assert_eq!(stored.state.seed, "example.com/root:1");
        assert_eq!(
            digest,
            stored
                .state
                .config_layers
                .last()
                .map(|layer| layer.manifest_digest.clone())
        );
        assert!(digest.is_some());
    }

    #[tokio::test]
    async fn adopt_document_seed_leaves_a_package_reference_to_the_legacy_path() {
        let data = StubTransportData::new();
        let bytes = serde_json::to_vec(&Manifest::Image(ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some("application/vnd.example.package".to_string()),
            ..Default::default()
        }))
        .unwrap();
        let digest = Algorithm::Sha256.hash(&bytes);
        data.write()
            .manifests
            .insert(key("example.com/legacy:1"), (bytes, digest.to_string()));
        let (_dir, manager) = host_manager(&data, "example.com/legacy:1");
        let resolved = manager.chain_host().unwrap().seed.clone();
        let adopted = manager
            .adopt_document_seed(
                resolved,
                TrustInputs::from_local_config(Config::default()),
                RUNNING.to_owned(),
            )
            .await
            .unwrap();
        assert_eq!(adopted, None);
        assert!(pointer(&manager).is_none());
    }

    #[tokio::test]
    async fn rule_source_sync_is_a_usable_trait_object() {
        let fake: &dyn RuleSourceSync = &FailingSync;
        assert!(fake.sync().await.is_err());
    }

    #[tokio::test]
    async fn refresh_commits_the_chain_and_its_documents() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            "extends = [\"example.com/base:1\"]\n",
            Some("1.0.0"),
        );
        let base = seed(&data, "example.com/base:1", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(outcome.committed);
        let stored = read_chain(&manager.chain_paths()).unwrap().unwrap();
        assert_eq!(stored.state.config_layers.len(), 2);
        assert_eq!(stored.state.root, "example.com/root:1");
        assert!(!stored.state.moved);
        assert!(stored.documents.iter().any(|(digest, _)| *digest == base));
    }

    /// Serves `reference`'s manifest under its digest address too and returns that digest.
    fn alias_by_digest(data: &StubTransportData, reference: &str) -> Digest {
        let (bytes, digest) = data.read().manifests.get(&key(reference)).cloned().unwrap();
        let repository = reference.split_once(':').map_or(reference, |(head, _)| head);
        data.write()
            .manifests
            .insert(key(&format!("{repository}@{digest}")), (bytes, digest.clone()));
        Digest::try_from(digest.as_str()).unwrap()
    }

    /// A host with a committed first generation, then one failure injected at the named step of § 7.9.
    async fn fx_stage_failure(step: u8) -> (tempfile::TempDir, PackageManager) {
        if step == 2 {
            // The seed cannot be fetched and its stored policy refuses the root.
            let (dir, manager, _) = succ_moved_host_with_unfetchable_seed(true, true).await;
            return (dir, manager);
        }
        let data = StubTransportData::new();
        let (dir, manager) = host_manager(&data, "example.com/root:1");
        refresh_generation(&data, &manager, "# one\n", "1.0.0").await;
        match step {
            // The chain lock is held, the pointer read and the host view built; no client to fetch with.
            1 => return (dir, manager.with_managed_config_client(None)),
            // The base is not served.
            3 => {
                seed(
                    &data,
                    "example.com/root:1",
                    "extends = [\"example.com/missing:1\"]\n",
                    Some("2.0.0"),
                );
            }
            // The root's requirement is unmet: the gate of step 3.
            33 => {
                seed(&data, "example.com/root:1", SUCC_BLOCKED, Some("2.0.0"));
            }
            // The root names a policy for its base, which is unsigned: verification of step 4.
            4 => {
                let policy = "[[trust.policy]]\nscope = \"example.com/base\"\nsigners = [{ kind = \"keyless\", identity = \"ci@example.com\", oidc_issuer = \"https://issuer.example\" }]\n";
                seed(
                    &data,
                    "example.com/root:1",
                    &format!("extends = [\"example.com/base:1\"]\n{policy}"),
                    Some("2.0.0"),
                );
                seed(&data, "example.com/base:1", "", Some("1.0.0"));
            }
            other => unreachable!("no failure staged for step {other}"),
        }
        (dir, manager)
    }

    /// ADR § 15.4: a failure injected after each of steps 1 to 4 of § 7.9 leaves `state/config-chain/` byte for byte.
    #[tokio::test]
    async fn refresh_failure_before_commit_writes_nothing_to_chain_state() {
        for step in [1, 2, 3, 33, 4] {
            let (_dir, manager) = fx_stage_failure(step).await;
            let paths = manager.chain_paths();
            let before = succ_tree(paths.root());
            assert!(
                before.contains_key(&std::path::PathBuf::from("documents")),
                "step {step}: staged a chain"
            );
            let result = manager
                .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
                .await;
            assert!(
                result.is_err(),
                "step {step}: the injected failure must fail the refresh: {result:?}"
            );
            assert_eq!(
                succ_tree(paths.root()),
                before,
                "step {step}: pointer and documents are untouched"
            );
        }
    }

    #[tokio::test]
    async fn refresh_failure_keeps_the_previous_pointer() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", Some("1.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        let before = pointer(&manager).unwrap();
        seed(
            &data,
            "example.com/root:1",
            "extends = [\"example.com/missing:1\"]\n",
            Some("2.0.0"),
        );
        assert!(
            manager
                .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
                .await
                .is_err()
        );
        assert_eq!(pointer(&manager).unwrap().resolved_at, before.resolved_at);
        assert_eq!(pointer(&manager).unwrap().config_layers, before.config_layers);
    }

    #[tokio::test]
    async fn refresh_refuses_any_chain_the_load_would_refuse_and_keeps_the_previous_one() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", Some("1.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        let before = pointer(&manager).unwrap();
        // A relative blob directory is a refusal at load that is not a mirror refusal.
        seed(
            &data,
            "example.com/root:1",
            "[blobs]\ndirs = [\"relative\"]\n",
            Some("2.0.0"),
        );
        let error = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .expect_err("the load would refuse this chain");
        assert!(error.to_string().contains("example.com/root:1"), "{error}");
        assert_eq!(pointer(&manager).unwrap().config_layers, before.config_layers);
    }

    #[tokio::test]
    async fn refresh_refuses_a_chain_whose_mirror_this_host_refuses_and_keeps_the_previous_one() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            "[registry]\ndefault = \"one.example\"\n",
            None,
        );
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        let before = pointer(&manager).unwrap();
        seed(
            &data,
            "example.com/root:1",
            "[mirrors]\n\"example.com\" = \"http://mirror.test:9\"\n",
            None,
        );
        let error = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                crate::Error::Document(DocumentError::MirrorRefused { ref reference, ref key, .. })
                    if reference == "example.com/root:1" && key == "example.com"
            ),
            "{error:?}"
        );
        assert!(error.to_string().contains("example.com/root:1"));
        assert_eq!(pointer(&manager).unwrap(), before, "the previous chain stays live");
    }

    #[tokio::test]
    async fn refresh_refuses_a_layer_that_needs_a_newer_ocx() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "[requires]\nocx = \">=99.0.0\"\n", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let error = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            crate::Error::Document(DocumentError::RequiresNewerOcx(
                ManagedConfigError::RequiresNewerOcx { .. }
            ))
        ));
        assert!(pointer(&manager).is_none());
    }

    #[tokio::test]
    async fn lower_version_followed_with_warning_and_previous_version_reported() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        let older = seed(&data, "example.com/root:1", "# older\n", Some("1.0.0"));
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert_eq!(outcome.downgrades.len(), 1);
        assert_eq!(outcome.downgrades[0].reference, "example.com/root:1");
        assert_eq!(outcome.downgrades[0].previous_version, "2.0.0");
        assert_eq!(outcome.downgrades[0].version, "1.0.0");
        assert!(
            outcome
                .warnings
                .iter()
                .any(|line| line.contains("example.com/root:1") && line.contains("2.0.0") && line.contains("1.0.0")),
            "the warning names the layer and both versions: {:?}",
            outcome.warnings
        );
        // Followed: the lower version is the accepted state, not refused.
        assert!(outcome.committed);
        let layer = &pointer(&manager).unwrap().config_layers[0];
        assert_eq!(layer.version.as_deref(), Some("1.0.0"));
        assert_eq!(layer.config_digest, older);
    }

    #[tokio::test]
    async fn downgrade_warning_skipped_when_either_version_absent() {
        // (previous, now): an absent annotation on either side, and a tag-like value that is not a version.
        let cases = [
            (Some("2.0.0"), None),
            (None, Some("1.0.0")),
            (Some("nightly"), Some("1.0.0")),
            (Some("2.0.0"), Some("nightly")),
        ];
        for (before, after) in cases {
            let data = StubTransportData::new();
            seed(&data, "example.com/root:1", "", before);
            let (_dir, manager) = host_manager(&data, "example.com/root:1");
            manager
                .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
                .await
                .unwrap();
            let moved = seed(&data, "example.com/root:1", "# moved\n", after);
            let outcome = manager
                .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
                .await
                .unwrap();
            assert!(outcome.downgrades.is_empty(), "{before:?} -> {after:?}");
            assert!(
                outcome.warnings.is_empty(),
                "{before:?} -> {after:?}: {:?}",
                outcome.warnings
            );
            assert!(outcome.committed);
            assert_eq!(
                pointer(&manager).unwrap().config_layers[0].config_digest,
                moved,
                "followed"
            );
        }
    }

    #[tokio::test]
    async fn refresh_keeps_the_commit_when_the_rule_source_sync_fails() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &FailingSync)
            .await
            .unwrap();
        assert!(outcome.committed);
        assert!(
            outcome
                .warnings
                .iter()
                .any(|line| line.contains("rule sources were not synced"))
        );
        assert!(pointer(&manager).is_some());
    }

    #[tokio::test]
    async fn second_refresh_waits_on_lock_and_tick_skips() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let held = manager.lock_chain(Duration::from_secs(5)).await.unwrap();
        // A tick yields once its remaining time is spent.
        let request = RefreshRequest {
            version: None,
            deadline: Some(Instant::now() + Duration::from_millis(100)),
        };
        let outcome = manager.refresh_chain(request, &NoRuleSourceSync).await.unwrap();
        assert!(outcome.skipped && !outcome.committed);
        assert!(pointer(&manager).is_none());

        // A refresh without a deadline waits for the holder, then commits.
        let waiting = manager.refresh_chain(RefreshRequest::default(), &NoRuleSourceSync);
        let release = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(
                pointer(&manager).is_none(),
                "the second refresh committed while the lock was held"
            );
            drop(held);
        };
        let (outcome, ()) = tokio::join!(waiting, release);
        let outcome = outcome.unwrap();
        assert!(outcome.committed && !outcome.skipped);
        assert!(pointer(&manager).is_some());
    }

    /// A legacy seed with no successor writes no chain state (ADR 11.3), the lock directory included.
    #[tokio::test]
    async fn taking_the_chain_lock_creates_no_chain_state() {
        let data = StubTransportData::new();
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let held = manager.lock_chain(Duration::from_secs(5)).await.unwrap();
        assert!(!manager.chain_paths().root().exists());
        drop(held);
    }

    #[tokio::test]
    async fn refresh_records_a_pin_that_replaced_a_digest() {
        let data = StubTransportData::new();
        let pinned = seed(&data, "example.com/base:1", "# pinned\n", None);
        let manifest_digest = {
            let mut inner = data.write();
            let served = inner.manifests.get(&key("example.com/base:1")).unwrap().clone();
            inner
                .manifests
                .insert(key(&format!("example.com/base@{}", served.1)), served.clone());
            served.1
        };
        seed(&data, "example.com/mid:1", "extends = [\"example.com/base:1\"]\n", None);
        seed(
            &data,
            "example.com/root:1",
            &format!("extends = [\"example.com/mid:1\", \"example.com/base@{manifest_digest}\"]\n"),
            None,
        );
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(outcome.committed);
        let state = pointer(&manager).unwrap();
        let base = state
            .config_layers
            .iter()
            .find(|layer| layer.reference.contains("base"))
            .unwrap();
        assert_eq!(base.config_digest, pinned);
        assert!(base.pin_entry.is_some(), "{base:?}");
    }

    fn succ_reads(data: &StubTransportData, needle: &str) -> usize {
        data.read()
            .manifest_reads
            .iter()
            .filter(|key| key.contains(needle))
            .count()
    }

    /// A legacy managed-config package: its payload is a flat `config.toml` in a tar+gzip layer.
    fn succ_seed_legacy(data: &StubTransportData, reference: &str, config_toml: &str) {
        let layer = ocx_config::managed_config::test_support::gzip_tar(&[("config.toml", config_toml.as_bytes())]);
        ocx_config::managed_config::test_support::seed_package(
            data,
            &identifier_of(reference).unwrap(),
            layer,
            ("any", "any"),
            None,
            ocx_oci::media_type::MEDIA_TYPE_TAR_GZ,
        );
    }

    /// An image manifest that declares an artifact type this ocx does not know.
    fn succ_seed_unknown_kind(data: &StubTransportData, reference: &str) {
        let manifest = ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some("application/vnd.example.unknown.v9".to_string()),
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&Manifest::Image(manifest)).unwrap();
        let digest = Algorithm::Sha256.hash(&bytes);
        data.write()
            .manifests
            .insert(key(reference), (bytes, digest.to_string()));
    }

    /// Writes a legacy snapshot as an earlier `ocx config update` would have left it.
    async fn succ_persist_snapshot(manager: &PackageManager, reference: &str, config_toml: &str) {
        ocx_config::managed_config::persist_managed_config(
            &manager.file_structure.state.managed_config(),
            &identifier_of(reference).unwrap(),
            ocx_config::managed_config::FetchedManagedConfig {
                manifest_digest: Algorithm::Sha256.hash(config_toml.as_bytes()),
                config_text: config_toml.to_owned(),
            },
        )
        .await
        .unwrap();
    }

    const SUCC_BLOCKED: &str = "[requires]\nocx = \">=99.0.0\"\n";

    async fn refresh_run(manager: &PackageManager) -> RefreshOutcome {
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap()
    }

    /// Serves `toml` as the root and refreshes; returns the config digest of the document now live.
    async fn refresh_generation(
        data: &StubTransportData,
        manager: &PackageManager,
        toml: &str,
        version: &str,
    ) -> Digest {
        let digest = seed(data, "example.com/root:1", toml, Some(version));
        refresh_run(manager).await;
        digest
    }

    /// The live pointer and the documents it names.
    fn refresh_live(manager: &PackageManager) -> (ChainState, Vec<(Digest, Vec<u8>)>) {
        let stored = read_chain(&manager.chain_paths()).unwrap().unwrap();
        (stored.state, stored.documents)
    }

    fn refresh_pulls(data: &StubTransportData) -> usize {
        data.read()
            .calls
            .iter()
            .filter(|call| call.starts_with("pull_blob_streaming:"))
            .count()
    }

    #[tokio::test]
    async fn legacy_refresh_failure_does_not_fail_chain_refresh() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        refresh_run(&manager).await;
        manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap();
        // A move recorded against a legacy seed has no seed document; its legacy refresh cannot read this seed.
        let mut state = pointer(&manager).unwrap();
        assert!(state.moved);
        state.seed_config_digest = None;
        write_pointer(&manager.chain_paths(), &state).unwrap();

        let outcome = refresh_run(&manager).await;
        assert!(outcome.committed, "{outcome:?}");
        assert!(
            matches!(outcome.legacy_refresh, LegacyRefresh::Failed(_)),
            "{outcome:?}"
        );
        assert!(pointer(&manager).unwrap().moved);
    }

    #[tokio::test]
    async fn refresh_crash_between_documents_and_pointer_leaves_previous_chain() {
        let data = StubTransportData::new();
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        refresh_generation(&data, &manager, "# one\n", "1.0.0").await;
        let before = refresh_live(&manager);
        let paths = manager.chain_paths();

        // A running version that pushes the pointer over its size cap lets the documents land and refuses the
        // pointer's write: the state a crash between step 5's two writes leaves, staged without permission bits.
        let host = manager.chain_host().unwrap().clone();
        let oversize = ChainHost {
            running_version: format!("0.7.0+{}", "a".repeat(300_000)),
            ..host.clone()
        };
        let manager = manager.with_chain_host(Some(oversize));
        let second = seed(&data, "example.com/root:1", "# two\n", Some("2.0.0"));
        let error = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .expect_err("the pointer cannot be written");
        assert!(
            matches!(&error, crate::Error::InternalFile(path, source)
                if path.ends_with("config-chain") && source.to_string().contains("limit")),
            "{error:?}"
        );
        assert!(
            paths.document(&second).exists(),
            "the new document was written before the pointer"
        );
        assert_eq!(
            refresh_live(&manager),
            before,
            "the previous chain is still live, whole"
        );

        // The litter is removed by the next refresh that commits.
        let manager = manager.with_chain_host(Some(host));
        let third = seed(&data, "example.com/root:1", "# three\n", Some("3.0.0"));
        refresh_run(&manager).await;
        assert!(!paths.document(&second).exists());
        assert!(paths.document(&third).exists());
    }

    #[tokio::test]
    async fn refresh_never_trusts_registry_reported_digest() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", Some("1.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        refresh_run(&manager).await;
        let before = pointer(&manager).unwrap();
        let reference = key("example.com/root:1");
        let bytes = data.read().manifests[&reference].0.clone();
        assert_eq!(
            before.config_layers[0].manifest_digest,
            Algorithm::Sha256.hash(&bytes),
            "the recorded digest is computed from the received bytes"
        );

        // The registry now reports another digest for the same bytes.
        let lie = Algorithm::Sha256.hash(b"other").to_string();
        data.write().manifests.insert(reference, (bytes, lie));
        let error = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                crate::Error::OciClient(ocx_oci::client::error::ClientError::DigestMismatch { .. })
            ),
            "{error:?}"
        );
        assert_eq!(pointer(&manager).unwrap(), before, "the previous chain stays live");
    }

    #[tokio::test]
    async fn refresh_absent_base_exits_79_and_keeps_chain() {
        let data = StubTransportData::new();
        seed(&data, "example.com/base:1", "# base\n", None);
        seed(
            &data,
            "example.com/root:1",
            "extends = [\"example.com/base:1\"]\n",
            None,
        );
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        refresh_run(&manager).await;
        let before = refresh_live(&manager);

        data.write().manifests.remove(&key("example.com/base:1"));
        let error = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap_err();
        assert!(
            matches!(&error, crate::Error::Document(DocumentError::NotFound { reference }) if reference == "example.com/base:1"),
            "{error:?}"
        );
        let code = ocx_exit::ClassifyExitCode::classify(&error);
        assert_eq!(code.map(|code| code as u8), Some(79), "{error:?}");
        assert_eq!(refresh_live(&manager), before);
    }

    #[tokio::test]
    async fn refresh_skips_config_blob_only_when_stored_document_hashes() {
        let data = StubTransportData::new();
        let digest = seed(&data, "example.com/root:1", "# doc\n", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let document = manager.chain_paths().document(&digest);
        refresh_run(&manager).await;
        assert_eq!(refresh_pulls(&data), 1, "a cold refresh pulls the blob");
        refresh_run(&manager).await;
        assert_eq!(
            refresh_pulls(&data),
            1,
            "a stored document that hashes is not pulled again"
        );

        std::fs::write(&document, b"# tampered\n").unwrap();
        refresh_run(&manager).await;
        assert_eq!(
            refresh_pulls(&data),
            2,
            "a stored copy that does not hash is pulled again"
        );
        assert_eq!(
            std::fs::read(&document).unwrap(),
            b"# doc\n",
            "and replaced by the right bytes"
        );

        std::fs::remove_file(&document).unwrap();
        refresh_run(&manager).await;
        assert_eq!(refresh_pulls(&data), 3, "an absent copy is pulled again");
    }

    #[tokio::test]
    async fn prune_keeps_previous_generation_documents() {
        let data = StubTransportData::new();
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let paths = manager.chain_paths();
        let first = refresh_generation(&data, &manager, "# one\n", "1.0.0").await;
        let second = refresh_generation(&data, &manager, "# two\n", "2.0.0").await;
        assert!(
            paths.document(&first).exists(),
            "the previous generation survives one refresh"
        );
        assert!(paths.document(&second).exists());

        let third = refresh_generation(&data, &manager, "# three\n", "3.0.0").await;
        assert!(!paths.document(&first).exists(), "two generations back is pruned");
        assert!(paths.document(&second).exists());
        assert!(paths.document(&third).exists());
    }

    #[tokio::test]
    async fn reader_holding_old_pointer_survives_one_refresh() {
        let data = StubTransportData::new();
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let paths = manager.chain_paths();
        refresh_generation(&data, &manager, "# one\n", "1.0.0").await;
        let held = read_pointer(&paths).unwrap().unwrap();

        refresh_generation(&data, &manager, "# two\n", "2.0.0").await;
        // The reader still holds the old pointer: each document it names is there and hashes to its name.
        for layer in &held.config_layers {
            let bytes = std::fs::read(paths.document(&layer.config_digest)).expect("the old document is still there");
            assert_eq!(layer.config_digest.algorithm().hash(&bytes), layer.config_digest);
        }
    }

    #[tokio::test]
    async fn successor_first_passing_candidate_offered() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/next:2")
        );
        assert!(pointer(&manager).is_none(), "check writes nothing");

        // A blocked candidate is passed over; of the two that apply, the first in order is offered and the
        // second is never fetched.
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/blocked:3", "example.com/oka:2", "example.com/okb:1"]),
            None,
        );
        seed(&data, "example.com/blocked:3", SUCC_BLOCKED, None);
        seed(&data, "example.com/oka:2", "", None);
        seed(&data, "example.com/okb:1", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/oka:2"),
            "{check:?}"
        );
        assert_eq!(
            succ_reads(&data, "example.com/okb"),
            0,
            "the candidate after the offer is not read"
        );
    }

    #[tokio::test]
    async fn successor_legacy_package_candidate_skipped() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/legacy:2", "example.com/next:3"]),
            None,
        );
        succ_seed_legacy(&data, "example.com/legacy:2", "");
        seed(&data, "example.com/next:3", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/next:3"),
            "{check:?}"
        );

        // Alone, the legacy package is neither offered nor blocked: it is skipped with its reason.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/legacy:2"]), None);
        succ_seed_legacy(&data, "example.com/legacy:2", "");
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Unreadable { ref cause, .. })
                if matches!(**cause, crate::Error::Document(DocumentError::ArtifactUnexpected { .. }))),
            "{check:?}"
        );
    }

    #[tokio::test]
    async fn successor_unknown_kind_skipped() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/mystery:2", "example.com/next:3"]),
            None,
        );
        succ_seed_unknown_kind(&data, "example.com/mystery:2");
        seed(&data, "example.com/next:3", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/next:3"),
            "{check:?}"
        );

        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/mystery:2"]),
            None,
        );
        succ_seed_unknown_kind(&data, "example.com/mystery:2");
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Unreadable { ref cause, .. })
                if matches!(**cause, crate::Error::Document(DocumentError::ArtifactUnexpected { .. }))),
            "{check:?}"
        );
    }

    #[tokio::test]
    async fn successor_offer_does_not_follow_a_candidates_own_successor() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", &successor(&["example.com/far:3"]), None);
        seed(&data, "example.com/far:3", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/next:2"),
            "{check:?}"
        );
        assert_eq!(
            succ_reads(&data, "example.com/far"),
            0,
            "the candidate's own successor is not fetched"
        );

        // A blocked candidate whose own successor applies stays blocked: the offer never hops past it.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(
            &data,
            "example.com/next:2",
            &format!("{}{SUCC_BLOCKED}", successor(&["example.com/far:3"])),
            None,
        );
        seed(&data, "example.com/far:3", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Blocked { ref source, .. }) if source == "example.com/next:2"),
            "{check:?}"
        );
        assert_eq!(succ_reads(&data, "example.com/far"), 0);
    }

    #[tokio::test]
    async fn successor_more_than_eight_entries_truncated_with_warning() {
        let names: Vec<String> = (1..=9).map(|index| format!("example.com/c{index}:1")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let seed_candidates = |data: &StubTransportData| {
            for name in &names[..8] {
                seed(data, name, SUCC_BLOCKED, None);
            }
            // The ninth would apply, so reading it would change the answer.
            seed(data, &names[8], "", None);
        };

        // A `config.v2` root.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&refs), None);
        seed_candidates(&data);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(
            outcome
                .warnings
                .iter()
                .any(|line| line.contains("more than 8 successors")),
            "{:?}",
            outcome.warnings
        );
        assert!(
            matches!(outcome.successor, Some(SuccessorOffer::Blocked { ref source, .. }) if source == "example.com/c1:1"),
            "{:?}",
            outcome.successor
        );
        assert_eq!(succ_reads(&data, "example.com/c9"), 0, "the ninth entry is never read");

        // A legacy payload root.
        let data = StubTransportData::new();
        succ_seed_legacy(&data, "example.com/root:1", &successor(&refs));
        seed_candidates(&data);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(outcome.legacy_seed);
        assert!(
            outcome
                .warnings
                .iter()
                .any(|line| line.contains("more than 8 successors")),
            "{:?}",
            outcome.warnings
        );
        assert_eq!(succ_reads(&data, "example.com/c9"), 0);

        // Exactly eight is not truncated.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&refs[..8]), None);
        seed_candidates(&data);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
    }

    #[tokio::test]
    async fn successor_read_from_fetched_payload_never_from_persisted_snapshot() {
        // The fetched payload names `next`; the stale snapshot on disk names `stale`.
        let data = StubTransportData::new();
        succ_seed_legacy(&data, "example.com/root:1", &successor(&["example.com/next:2"]));
        seed(&data, "example.com/next:2", "", None);
        seed(&data, "example.com/stale:9", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        succ_persist_snapshot(&manager, "example.com/root:1", &successor(&["example.com/stale:9"])).await;
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/next:2"),
            "{check:?}"
        );
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(outcome.legacy_seed);
        assert!(
            matches!(outcome.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/next:2"),
            "{:?}",
            outcome.successor
        );
        assert_eq!(
            succ_reads(&data, "example.com/stale"),
            0,
            "the persisted snapshot is not consulted"
        );

        // The line dropped its successor: a snapshot that still names one offers nothing.
        let data = StubTransportData::new();
        succ_seed_legacy(&data, "example.com/root:1", "");
        seed(&data, "example.com/stale:9", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        succ_persist_snapshot(&manager, "example.com/root:1", &successor(&["example.com/stale:9"])).await;
        let check = manager.check_chain().await.unwrap();
        assert!(matches!(check.successor, Some(SuccessorOffer::None)), "{check:?}");
        assert_eq!(succ_reads(&data, "example.com/stale"), 0);
    }

    #[tokio::test]
    async fn successor_the_load_would_refuse_is_skipped_for_a_later_valid_one() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/bad:2", "example.com/good:3"]),
            None,
        );
        // A relative blob directory passes the gate and verification and is refused only at load.
        seed(&data, "example.com/bad:2", "[blobs]\ndirs = [\"relative\"]\n", None);
        seed(&data, "example.com/good:3", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/good:3"),
            "{check:?}"
        );
    }

    #[tokio::test]
    async fn requires_on_base_applies_to_whole_chain() {
        // A candidate whose own header is open but whose base needs a newer ocx is blocked.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(
            &data,
            "example.com/next:2",
            "extends = [\"example.com/base:1\"]\n",
            None,
        );
        seed(&data, "example.com/base:1", SUCC_BLOCKED, None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Blocked { ref source, ref refusal, .. }) if source == "example.com/next:2" && matches!(refusal, GateRefusal::Unmet { requirement, .. } if requirement == ">=99.0.0")),
            "{check:?}"
        );

        // The same chain with a requirement this ocx meets is offered: the gate reads the base, not a veto.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(
            &data,
            "example.com/next:2",
            "extends = [\"example.com/base:1\"]\n",
            None,
        );
        seed(&data, "example.com/base:1", "[requires]\nocx = \">=0.1.0\"\n", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { .. })),
            "{check:?}"
        );

        // A refresh of a root whose base needs a newer ocx refuses the whole chain and keeps the previous one.
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            "extends = [\"example.com/base:1\"]\n",
            None,
        );
        seed(&data, "example.com/base:1", SUCC_BLOCKED, None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let error = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                crate::Error::Document(DocumentError::RequiresNewerOcx(
                    ManagedConfigError::RequiresNewerOcx { .. }
                ))
            ),
            "{error:?}"
        );
        assert!(pointer(&manager).is_none());
    }

    #[tokio::test]
    async fn successor_requires_unmet_reported_blocked() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", "[requires]\nocx = \">=99.0.0\"\n", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Blocked { ref source, ref layer, ref refusal })
                if source == "example.com/next:2" && blocked_reason(layer, refusal) == "needs ocx >=99.0.0"),
            "{check:?}"
        );

        // The refresh that fetched the root still commits: a blocked successor is reported, never an error.
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(outcome.committed);
        assert!(
            matches!(outcome.successor, Some(SuccessorOffer::Blocked { .. })),
            "{:?}",
            outcome.successor
        );
    }

    /// Seeds a chain of `length` documents, `example.com/{name}0:1` down to `{name}{length-1}:1`.
    /// With `dangling`, the last document extends a reference nothing serves, so the fetch fails after `length` reads.
    fn seed_chain(data: &StubTransportData, name: &str, length: usize, root_toml: &str, dangling: bool) {
        for index in 0..length {
            let mut toml = if index == 0 {
                root_toml.to_owned()
            } else {
                String::new()
            };
            if index + 1 < length {
                toml.push_str(&format!("extends = [\"example.com/{name}{}:1\"]\n", index + 1));
            } else if dangling {
                toml.push_str(&format!("extends = [\"example.com/{name}gone:1\"]\n"));
            }
            // `extends` is a header key: it must precede any table.
            let toml = if index == 0 && toml.starts_with('[') {
                let (tables, extends) = toml.split_at(toml.find("extends").unwrap_or(toml.len()));
                format!("{extends}{tables}")
            } else {
                toml
            };
            seed(data, &format!("example.com/{name}{index}:1"), &toml, None);
        }
    }

    #[tokio::test]
    async fn successor_offer_stops_at_sixty_four_documents() {
        let data = StubTransportData::new();
        let blocked = "[requires]\nocx = \">=99.0.0\"\n";
        // Four candidates of 20 documents pass the 64-document budget; the fifth would apply but is never read.
        for name in ["a", "b", "c", "d"] {
            seed_chain(&data, name, 20, blocked, false);
        }
        seed(&data, "example.com/ok0:1", "", None);
        seed(
            &data,
            "example.com/root:1",
            &successor(&[
                "example.com/a0:1",
                "example.com/b0:1",
                "example.com/c0:1",
                "example.com/d0:1",
                "example.com/ok0:1",
            ]),
            None,
        );
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Blocked { ref source, .. }) if source == "example.com/a0:1"),
            "{check:?}"
        );
        let ok_reads = data
            .read()
            .manifest_reads
            .iter()
            .filter(|key| key.contains("example.com/ok0"))
            .count();
        assert_eq!(ok_reads, 0, "the candidate past the budget is never fetched");
        // 20 + 20 + 20 documents, then four of the fourth chain: the 65th document is never read.
        assert!(succ_reads(&data, "example.com/d3:1") > 0, "the 64th document is read");
        assert_eq!(
            succ_reads(&data, "example.com/d4:1"),
            0,
            "the 65th document is not read"
        );
    }

    #[tokio::test]
    async fn a_failing_candidate_charges_the_documents_it_fetched() {
        let data = StubTransportData::new();
        // Three candidates read 25 documents each before the missing base fails them: 75 passes the budget.
        for name in ["a", "b", "c"] {
            seed_chain(&data, name, 25, "", true);
        }
        seed(&data, "example.com/ok0:1", "", None);
        seed(
            &data,
            "example.com/root:1",
            &successor(&[
                "example.com/a0:1",
                "example.com/b0:1",
                "example.com/c0:1",
                "example.com/ok0:1",
            ]),
            None,
        );
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Unreadable { .. })),
            "{check:?}"
        );
        let ok_reads = data
            .read()
            .manifest_reads
            .iter()
            .filter(|key| key.contains("example.com/ok0"))
            .count();
        assert_eq!(
            ok_reads, 0,
            "failed candidates' fetched documents count against the budget"
        );
    }

    #[tokio::test]
    async fn check_skips_a_blocked_candidate_for_a_later_one_that_applies() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/new:3", "example.com/old:2"]),
            None,
        );
        seed(&data, "example.com/new:3", "[requires]\nocx = \">=99.0.0\"\n", None);
        seed(&data, "example.com/old:2", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { ref source, .. }) if source == "example.com/old:2")
        );
    }

    #[tokio::test]
    async fn check_reports_none_without_a_successor_and_unreadable_when_none_resolves() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        assert!(matches!(
            manager.check_chain().await.unwrap().successor,
            Some(SuccessorOffer::None)
        ));

        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/gone:1"]), None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        assert!(matches!(
            manager.check_chain().await.unwrap().successor,
            Some(SuccessorOffer::Unreadable { .. })
        ));
    }

    #[tokio::test]
    async fn upgrade_moves_to_the_successor_and_revert_returns_to_the_seed() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();

        let moved = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap();
        assert_eq!(
            moved,
            UpgradeOutcome::Moved {
                root: "example.com/next:2".into()
            }
        );
        let state = pointer(&manager).unwrap();
        assert!(state.moved);
        assert_eq!(state.root, "example.com/next:2");
        assert!(state.seed_config_digest.is_some());

        let reverted = manager.upgrade(UpgradeMode::Revert, &NoRuleSourceSync).await.unwrap();
        assert_eq!(reverted, UpgradeOutcome::Reverted);
        let state = pointer(&manager).unwrap();
        assert!(!state.moved);
        assert_eq!(state.root, "example.com/root:1");
    }

    #[tokio::test]
    async fn offer_and_move_agree_when_the_original_seed_no_longer_loads() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(matches!(
            manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap(),
            UpgradeOutcome::Moved { .. }
        ));

        // The moved root names a further successor, but the original seed now needs a newer ocx: the chain the
        // move would write is refused at load, so the offer must not advertise it.
        seed(&data, "example.com/root:1", "[requires]\nocx = \">=99.0.0\"\n", None);
        seed(
            &data,
            "example.com/next:2",
            &successor(&["example.com/next:3"]),
            Some("2.0.1"),
        );
        seed(&data, "example.com/next:3", "", Some("3.0.0"));

        let check = manager.check_chain().await.unwrap();
        assert!(
            !matches!(check.successor, Some(SuccessorOffer::Offered { .. })),
            "offered a successor the move cannot write: {check:?}"
        );
        let moved = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await;
        assert!(
            matches!(moved, Ok(UpgradeOutcome::None(_))),
            "the move agrees with the offer: {moved:?}"
        );
        assert_eq!(pointer(&manager).unwrap().root, "example.com/next:2");
    }

    #[tokio::test]
    async fn revert_without_a_recorded_move_is_not_moved() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        assert_eq!(
            manager.upgrade(UpgradeMode::Revert, &NoRuleSourceSync).await.unwrap(),
            UpgradeOutcome::NotMoved
        );
    }

    /// Seeds a legacy managed-config package (tar+gzip payload) at `reference`.
    fn succ_legacy_seed(data: &StubTransportData, reference: &str, toml: &str) {
        use ocx_config::managed_config::test_support::{gzip_tar, seed_package};
        seed_package(
            data,
            &identifier_of(reference).unwrap(),
            gzip_tar(&[("config.toml", toml.as_bytes())]),
            ("any", "any"),
            None,
            ocx_oci::media_type::MEDIA_TYPE_TAR_GZ,
        );
    }

    /// Every file under `root` with its bytes, for before/after comparisons. A lock file is listed with no bytes:
    /// Windows locks are mandatory, so reading one while its lock is held fails.
    fn succ_tree(root: &std::path::Path) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        fn walk(
            dir: &std::path::Path,
            root: &std::path::Path,
            out: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>,
        ) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let path = entry.path();
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                if path.is_dir() {
                    out.insert(relative.clone(), Vec::new());
                    walk(&path, root, out);
                } else if relative.starts_with("locks") {
                    out.insert(relative, Vec::new());
                } else {
                    out.insert(relative, std::fs::read(&path).unwrap());
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    /// The rows of the § 7.8.3 state table; each names one host state.
    #[derive(Clone, Copy, Debug)]
    enum SuccRow {
        NoSeed,
        LegacyOfferable,
        LegacyBlocked,
        LegacyNone,
        LegacyUnreadable,
        MovedOfferable,
        MovedNothingFurther,
        DirectUnmoved,
        DirectMoved,
        TornPointerOfferable,
        TornPointerNothingFurther,
        NewerPointerOfferable,
    }

    async fn succ_host(row: SuccRow) -> (tempfile::TempDir, PackageManager) {
        let data = StubTransportData::new();
        let next = successor(&["example.com/next:2"]);
        let blocked = "[requires]\nocx = \">=99.0.0\"\n";
        match row {
            SuccRow::NoSeed => {
                let (dir, manager) = host_manager(&data, "example.com/root:1");
                return (dir, manager.with_chain_host(None));
            }
            SuccRow::LegacyOfferable => {
                succ_legacy_seed(&data, "example.com/root:1", &next);
                seed(&data, "example.com/next:2", "", Some("2.0.0"));
            }
            SuccRow::LegacyBlocked => {
                succ_legacy_seed(&data, "example.com/root:1", &next);
                seed(&data, "example.com/next:2", blocked, None);
            }
            SuccRow::LegacyNone => succ_legacy_seed(&data, "example.com/root:1", ""),
            SuccRow::LegacyUnreadable => {
                succ_legacy_seed(&data, "example.com/root:1", &successor(&["example.com/gone:1"]));
            }
            SuccRow::MovedOfferable => {
                succ_legacy_seed(&data, "example.com/root:1", &next);
                seed(
                    &data,
                    "example.com/next:2",
                    &successor(&["example.com/next:3"]),
                    Some("2.0.0"),
                );
                seed(&data, "example.com/next:3", "", Some("3.0.0"));
            }
            SuccRow::MovedNothingFurther => {
                succ_legacy_seed(&data, "example.com/root:1", &next);
                seed(&data, "example.com/next:2", "", Some("2.0.0"));
            }
            SuccRow::DirectUnmoved
            | SuccRow::DirectMoved
            | SuccRow::TornPointerOfferable
            | SuccRow::NewerPointerOfferable => {
                seed(&data, "example.com/root:1", &next, None);
                seed(&data, "example.com/next:2", "", Some("2.0.0"));
            }
            SuccRow::TornPointerNothingFurther => {
                seed(&data, "example.com/root:1", "", None);
            }
        }
        let (dir, manager) = host_manager(&data, "example.com/root:1");
        let damaged = match row {
            SuccRow::TornPointerOfferable | SuccRow::TornPointerNothingFurther => {
                Some("schema_version = 1\nseed = \"exa")
            }
            SuccRow::NewerPointerOfferable => Some("schema_version = 99\nsomething_new = [1, 2]\n# ocx-chain-end\n"),
            _ => None,
        };
        if let Some(text) = damaged {
            let paths = manager.chain_paths();
            std::fs::create_dir_all(paths.root()).unwrap();
            std::fs::write(paths.pointer(), text).unwrap();
        }
        if matches!(
            row,
            SuccRow::MovedOfferable | SuccRow::MovedNothingFurther | SuccRow::DirectMoved
        ) {
            let moved = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap();
            assert!(matches!(moved, UpgradeOutcome::Moved { .. }), "{row:?}: {moved:?}");
        }
        (dir, manager)
    }

    fn succ_upgrade_label(outcome: &UpgradeOutcome) -> String {
        match outcome {
            UpgradeOutcome::Moved { root } => format!("moved:{root}"),
            UpgradeOutcome::Reverted => "reverted".into(),
            UpgradeOutcome::NotMoved => "not_moved".into(),
            UpgradeOutcome::Blocked { .. } => "blocked".into(),
            UpgradeOutcome::None(SuccessorOffer::Unreadable { .. }) => "unreadable".into(),
            UpgradeOutcome::None(_) => "none".into(),
        }
    }

    fn succ_check_label(outcome: &CheckOutcome) -> String {
        match &outcome.successor {
            Some(SuccessorOffer::Offered { source, .. }) => format!("offered:{source}"),
            Some(SuccessorOffer::Blocked { .. }) => "blocked".into(),
            Some(SuccessorOffer::Unreadable { .. }) => "unreadable".into(),
            Some(SuccessorOffer::None) | None => "none".into(),
        }
    }

    /// Every row of the § 7.8.3 table, each mode run on a fresh host of that state (exit codes are the command's).
    #[tokio::test]
    async fn upgrade_state_matrix() {
        let table = [
            (SuccRow::NoSeed, "none", "none", "not_moved"),
            (
                SuccRow::LegacyOfferable,
                "moved:example.com/next:2",
                "offered:example.com/next:2",
                "not_moved",
            ),
            (SuccRow::LegacyBlocked, "blocked", "blocked", "not_moved"),
            (SuccRow::LegacyNone, "none", "none", "not_moved"),
            (SuccRow::LegacyUnreadable, "unreadable", "unreadable", "not_moved"),
            (
                SuccRow::MovedOfferable,
                "moved:example.com/next:3",
                "offered:example.com/next:3",
                "reverted",
            ),
            (SuccRow::MovedNothingFurther, "none", "none", "reverted"),
            (
                SuccRow::DirectUnmoved,
                "moved:example.com/next:2",
                "offered:example.com/next:2",
                "not_moved",
            ),
            (SuccRow::DirectMoved, "none", "none", "reverted"),
            // A pointer this binary cannot use is read as no pointer by both modes: the check offers what the move
            // would move to, and is silent where the move changes nothing.
            (
                SuccRow::TornPointerOfferable,
                "moved:example.com/next:2",
                "offered:example.com/next:2",
                "not_moved",
            ),
            (SuccRow::TornPointerNothingFurther, "none", "none", "not_moved"),
            (
                SuccRow::NewerPointerOfferable,
                "moved:example.com/next:2",
                "offered:example.com/next:2",
                "not_moved",
            ),
        ];
        for (row, upgrade, check, revert) in table {
            let (_dir, manager) = succ_host(row).await;
            let outcome = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap();
            assert_eq!(succ_upgrade_label(&outcome), upgrade, "{row:?} upgrade");
            if matches!(outcome, UpgradeOutcome::Moved { .. }) {
                let state = pointer(&manager).unwrap();
                assert!(state.moved, "{row:?}: a move is recorded");
                assert_eq!(
                    state.seed, "example.com/root:1",
                    "{row:?}: the move stays bound to the seed"
                );
            }

            let (_dir, manager) = succ_host(row).await;
            let outcome = manager.check_chain().await.unwrap();
            assert_eq!(succ_check_label(&outcome), check, "{row:?} --check");

            let (_dir, manager) = succ_host(row).await;
            let outcome = manager.upgrade(UpgradeMode::Revert, &NoRuleSourceSync).await.unwrap();
            assert_eq!(succ_upgrade_label(&outcome), revert, "{row:?} --revert");
        }
    }

    /// A legacy root whose payload cannot be fetched or read is not "no successor readable": `upgrade`, its check and
    /// the refresh end with the cause the plain `config update` ends with.
    #[tokio::test]
    async fn a_legacy_root_whose_payload_cannot_be_read_fails_with_the_cause_in_every_mode() {
        let next = successor(&["example.com/next:2"]);
        let layer = ocx_config::managed_config::test_support::gzip_tar(&[("config.toml", next.as_bytes())]);
        let layer_digest = Algorithm::Sha256.hash(&layer).to_string();
        for cause in ["LayerDigestMismatch", "MissingConfigToml"] {
            let data = StubTransportData::new();
            succ_legacy_seed(&data, "example.com/root:1", &next);
            seed(&data, "example.com/next:2", "", Some("2.0.0"));
            match cause {
                // The registry serves other bytes than the layer descriptor names.
                "LayerDigestMismatch" => {
                    data.write().blobs.insert(layer_digest.clone(), b"tampered".to_vec());
                }
                // The package carries no `config.toml`: the payload the root exists to deliver is absent.
                _ => {
                    ocx_config::managed_config::test_support::seed_package(
                        &data,
                        &identifier_of("example.com/root:1").unwrap(),
                        ocx_config::managed_config::test_support::gzip_tar(&[("other.txt", &[][..])]),
                        ("any", "any"),
                        None,
                        ocx_oci::media_type::MEDIA_TYPE_TAR_GZ,
                    );
                }
            }
            let (_dir, manager) = host_manager(&data, "example.com/root:1");

            let plain = manager
                .update_managed_config(&manager.chain_host().unwrap().seed, None)
                .await
                .expect_err("the plain update fails on this payload");
            assert!(
                format!("{plain:?}").contains(cause),
                "{cause}: plain update ended with {plain:?}"
            );

            let upgrade = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await;
            let check = manager.check_chain().await;
            let refresh = manager
                .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
                .await;
            for (mode, outcome) in [
                ("upgrade", upgrade.map(|_| ())),
                ("check", check.map(|_| ())),
                ("refresh", refresh.map(|_| ())),
            ] {
                let error = outcome.expect_err(&format!("{cause}: {mode} must fail, not report a status"));
                assert!(
                    format!("{error:?}").contains(cause),
                    "{cause}: {mode} ended with {error:?}"
                );
            }
        }
    }

    /// The background tick on a legacy root whose payload stays unreadable throttles like a root with no
    /// successor: the marker is touched and the next tick sends no request, rather than re-fetching on every command.
    #[tokio::test]
    async fn the_tick_on_a_legacy_root_whose_payload_cannot_be_read_throttles() {
        let next = successor(&["example.com/next:2"]);
        let layer = ocx_config::managed_config::test_support::gzip_tar(&[("config.toml", next.as_bytes())]);
        let data = StubTransportData::new();
        succ_legacy_seed(&data, "example.com/root:1", &next);
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        data.write()
            .blobs
            .insert(Algorithm::Sha256.hash(&layer).to_string(), b"tampered".to_vec());
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let resolved = ResolvedManagedConfig {
            interval: Duration::from_secs(86_400),
            ..manager.chain_host().unwrap().seed.clone()
        };
        let marker = manager.file_structure.state.managed_config().refresh_marker();
        assert!(!marker.exists(), "setup: no marker before the first tick");

        manager.check_managed_config_refresh(&resolved).await;

        assert!(marker.exists(), "the tick must touch the throttle marker");
        let calls = data.read().calls.len();
        assert!(calls > 0, "setup: the first tick must have reached the registry");
        manager.check_managed_config_refresh(&resolved).await;
        assert_eq!(
            data.read().calls.len(),
            calls,
            "a second tick inside the interval must send no request"
        );
    }

    /// A directly seeded host's revert refreshes the seed's own chain: never a reseed, the move is forgotten.
    #[tokio::test]
    async fn upgrade_revert_on_a_directly_seeded_host_never_reseeds() {
        let (_dir, manager) = succ_host(SuccRow::DirectMoved).await;
        assert!(pointer(&manager).unwrap().moved);
        manager.upgrade(UpgradeMode::Revert, &NoRuleSourceSync).await.unwrap();
        let state = pointer(&manager).unwrap();
        assert!(!state.moved);
        assert_eq!(state.seed, "example.com/root:1");
        assert_eq!(state.root, "example.com/root:1");
    }

    const SUCC_POLICY: &str = "[[trust.policy]]\nscope = \"example.com/next\"\nsigners = [{ kind = \"keyless\", identity = \"ci@example.com\", oidc_issuer = \"https://issuer.example\" }]\n";

    /// `--check` names the candidate root's signers (`verified_by`, absent when unverified). A real signature is an
    /// acceptance case (`test_config_v2_signing.py`); here the verification the report reads is shown to run.
    #[tokio::test]
    async fn upgrade_check_reports_candidate_verified_by() {
        // Not covered by any policy: offered, nobody signed it, so there is no `verified_by`.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(check.successor, Some(SuccessorOffer::Offered { .. })),
            "{check:?}"
        );
        assert!(
            check.verified_by.is_empty(),
            "an unsigned candidate has no signer to report"
        );

        // The seed's policy covers the candidate root: the candidate is verified before it is offered, and this host
        // has no verification set up, so it is not offered.
        let data = StubTransportData::new();
        let root = format!("{}{SUCC_POLICY}", successor(&["example.com/next:2"]));
        seed(&data, "example.com/root:1", &root, None);
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        assert!(
            matches!(&check.successor, Some(SuccessorOffer::Unreadable { cause, .. }) if cause.to_string().contains("next:2")),
            "{check:?}"
        );
        assert!(check.verified_by.is_empty());
    }

    /// `config update --check` and `config upgrade --check` are one call: it writes nothing and waits for no lock.
    #[tokio::test]
    async fn check_forms_write_nothing_and_take_no_lock() {
        for row in [
            SuccRow::LegacyOfferable,
            SuccRow::MovedOfferable,
            SuccRow::DirectUnmoved,
        ] {
            let (dir, manager) = succ_host(row).await;
            let held = manager.lock_chain(Duration::from_secs(5)).await.unwrap();
            let before = succ_tree(dir.path());
            let check = tokio::time::timeout(Duration::from_secs(5), manager.check_chain())
                .await
                .unwrap_or_else(|_| panic!("{row:?}: --check waited for the chain lock"))
                .unwrap();
            assert!(
                matches!(check.successor, Some(SuccessorOffer::Offered { .. })),
                "{row:?}: {check:?}"
            );
            assert_eq!(succ_tree(dir.path()), before, "{row:?}: --check wrote state");
            drop(held);
        }
    }

    /// The pointer goes first (the one step that makes the legacy snapshot live again), then the documents; the
    /// rule-set pins stay.
    #[tokio::test]
    async fn revert_removes_pointer_first_then_documents_and_keeps_pins() {
        let (dir, manager) = succ_host(SuccRow::MovedNothingFurther).await;
        let paths = manager.chain_paths();
        let documents = paths.root().join("documents");
        assert!(paths.pointer().is_file() && documents.is_dir());
        let repository = ocx_oci::PackageRef::new_registry("ocx/patches/org", "example.com");
        let digest = ocx_oci::Algorithm::Sha256.hash(b"rules");
        let pin = crate::patch::admit::Pin {
            reference: format!("example.com/ocx/patches/org@{digest}"),
            digest,
            version: None,
            verified_by: Vec::new(),
        };
        crate::patch::admit::pin_admitted_digest(&manager.file_structure, &repository, &pin).unwrap();
        let snapshot_before =
            ocx_config::managed_config::read_managed_config_snapshot(&manager.file_structure.state.managed_config())
                .await
                .map(|snapshot| snapshot.config);

        let reverted = manager.upgrade(UpgradeMode::Revert, &NoRuleSourceSync).await.unwrap();
        assert_eq!(reverted, UpgradeOutcome::Reverted);
        assert!(!paths.pointer().exists(), "the pointer is gone");
        assert!(!documents.exists(), "the documents are gone");
        let kept = crate::patch::admit::all_pins(&manager.file_structure).unwrap();
        assert_eq!(
            kept.iter().map(|(_, _, kept)| kept).collect::<Vec<_>>(),
            [&pin],
            "pins stay"
        );
        let snapshot_after =
            ocx_config::managed_config::read_managed_config_snapshot(&manager.file_structure.state.managed_config())
                .await
                .map(|snapshot| snapshot.config);
        assert!(
            snapshot_after.is_some() && snapshot_after == snapshot_before,
            "the legacy snapshot is live again"
        );
        let _ = dir;

        // Order: with the pointer undeletable (a directory), nothing else may have been touched.
        let (_dir, manager) = succ_host(SuccRow::MovedNothingFurther).await;
        let paths = manager.chain_paths();
        let before = succ_tree(paths.root());
        std::fs::remove_file(paths.pointer()).unwrap();
        std::fs::create_dir(paths.pointer()).unwrap();
        assert!(remove_chain(&paths).is_err());
        let after = succ_tree(paths.root());
        for (path, bytes) in before.iter().filter(|(path, _)| path.starts_with("documents")) {
            assert_eq!(
                after.get(path),
                Some(bytes),
                "{path:?}: documents are removed only after the pointer"
            );
        }
    }

    /// A moved host whose seed cannot be fetched keeps verifying the root under the stored copy of the seed's policy.
    async fn succ_moved_host_with_unfetchable_seed(
        direct: bool,
        tighten: bool,
    ) -> (tempfile::TempDir, PackageManager, Option<Vec<u8>>) {
        let data = StubTransportData::new();
        let next = successor(&["example.com/next:2"]);
        let strict = format!("{next}{SUCC_POLICY}");
        if direct {
            seed(&data, "example.com/root:1", &next, None);
        } else {
            succ_legacy_seed(&data, "example.com/root:1", &next);
        }
        seed(&data, "example.com/next:2", "", Some("2.0.0"));
        let (dir, manager) = host_manager(&data, "example.com/root:1");
        let moved = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap();
        assert!(matches!(moved, UpgradeOutcome::Moved { .. }), "{moved:?}");

        if tighten {
            // The admin's seed now carries a policy for the successor; this host last stored that copy.
            if direct {
                let digest = Algorithm::Sha256.hash(strict.as_bytes());
                let paths = manager.chain_paths();
                write_document(&paths, &digest, strict.as_bytes()).unwrap();
                let mut state = pointer(&manager).unwrap();
                state.seed_config_digest = Some(digest);
                write_pointer(&paths, &state).unwrap();
            } else {
                let source = identifier_of("example.com/root:1").unwrap();
                ocx_config::managed_config::persist_managed_config(
                    &manager.file_structure.state.managed_config(),
                    &source,
                    ocx_config::managed_config::FetchedManagedConfig {
                        manifest_digest: Algorithm::Sha256.hash(strict.as_bytes()),
                        config_text: strict,
                    },
                )
                .await
                .unwrap();
            }
        }
        // The seed is gone from the registry: the refresh cannot fetch it.
        let reference = identifier_of("example.com/root:1").unwrap();
        let mut inner = data.write();
        inner.manifests.remove(&reference.to_string());
        inner.manifests.remove(&key("example.com/root:1"));
        drop(inner);
        let pointer_before = std::fs::read(manager.chain_paths().pointer()).ok();
        (dir, manager, pointer_before)
    }

    async fn succ_assert_stored_seed_policy_guards_the_root(direct: bool) {
        // Control: the stored seed names no policy, so the moved root refreshes as its own anchor.
        let (_dir, manager, _) = succ_moved_host_with_unfetchable_seed(direct, false).await;
        let outcome = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(outcome.committed);

        // The stored seed carries a policy for the root: the refresh verifies the root under it, and this host
        // cannot, so the refresh is refused and the previous chain stays.
        let (_dir, manager, pointer_before) = succ_moved_host_with_unfetchable_seed(direct, true).await;
        let refused = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap_err();
        assert!(
            matches!(
                refused,
                crate::Error::DocumentTrust(DocumentTrustError::SignatureRequired { .. })
            ),
            "{refused:?}"
        );
        assert_eq!(std::fs::read(manager.chain_paths().pointer()).ok(), pointer_before);
    }

    #[tokio::test]
    async fn moved_root_verified_under_stored_seed_policy_when_seed_fetch_fails() {
        succ_assert_stored_seed_policy_guards_the_root(false).await;
    }

    #[tokio::test]
    async fn directly_seeded_moved_root_verified_under_stored_seed_policy() {
        succ_assert_stored_seed_policy_guards_the_root(true).await;
    }

    #[tokio::test]
    async fn explicit_version_sync_recorded_as_root_version() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "# tag one\n", Some("1.0.0"));
        let two = seed(&data, "example.com/root:2", "# tag two\n", Some("2.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");

        let plain = manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        assert!(plain.committed);
        assert_eq!(
            pointer(&manager).unwrap().root_version,
            None,
            "a plain refresh records no version"
        );

        // A tag, a digest and `tag@digest` are each one sync of the root.
        let pinned = alias_by_digest(&data, "example.com/root:2");
        let tagged_entry = data.read().manifests[&key("example.com/root:2")].clone();
        data.write()
            .manifests
            .insert(key(&format!("example.com/root:2@{pinned}")), tagged_entry);
        for version in ["2".to_owned(), pinned.to_string(), format!("2@{pinned}")] {
            let request = RefreshRequest {
                version: Some(version.clone()),
                ..RefreshRequest::default()
            };
            manager.refresh_chain(request, &NoRuleSourceSync).await.unwrap();
            let state = pointer(&manager).unwrap();
            assert_eq!(state.root_version.as_deref(), Some(version.as_str()));
            assert_eq!(
                state.root, "example.com/root:1",
                "the root reference is the seed's, the version is a sync of it"
            );
            assert_eq!(
                state.config_layers[0].config_digest, two,
                "{version}: the document of that version is accepted"
            );
        }

        // The next plain update follows the root's tag again and records no version.
        manager
            .refresh_chain(RefreshRequest::default(), &NoRuleSourceSync)
            .await
            .unwrap();
        let state = pointer(&manager).unwrap();
        assert_eq!(state.root_version, None);
        assert_ne!(state.config_layers[0].config_digest, two);
    }

    #[tokio::test]
    async fn upgrade_with_only_blocked_candidates_moves_nothing() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/next:2"]), None);
        seed(&data, "example.com/next:2", "[requires]\nocx = \">=99.0.0\"\n", None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let outcome = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap();
        assert!(
            matches!(
                &outcome,
                UpgradeOutcome::Blocked { layer, refusal: GateRefusal::Unmet { requirement, .. }, .. }
                    if layer == "example.com/next:2" && requirement == ">=99.0.0"
            ),
            "the gate's refusal travels typed: {outcome:?}"
        );
        assert!(pointer(&manager).is_none());
    }

    #[tokio::test]
    async fn apply_tick_refreshes_a_chain_that_is_not_usable() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "", Some("1.0.0"));
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        assert!(!manager.chain_usable().await);
        let host_seed = manager.chain_host().unwrap().seed.clone();
        let outcome = manager.check_managed_config_refresh(&host_seed).await;
        assert!(
            matches!(
                outcome,
                super::super::managed_config::ManagedConfigRefreshOutcome::Applied { .. }
            ),
            "{outcome:?}"
        );
        assert!(manager.chain_usable().await);
    }

    /// The offer keeps the typed failure of the first candidate that failed, so a command can fail by its code.
    #[tokio::test]
    async fn an_unreadable_successor_carries_the_cause_of_its_first_failed_candidate() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &successor(&["example.com/gone:1"]), None);
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        let Some(SuccessorOffer::Unreadable { cause, .. }) = check.successor else {
            panic!("an absent candidate is unreadable: {check:?}");
        };
        assert_eq!(
            ocx_exit::ClassifyExitCode::classify(&*cause),
            Some(ocx_exit::ExitCode::NotFound)
        );
        assert_eq!(
            cause.to_string(),
            "the successor 'example.com/gone:1' could not be read"
        );

        // A legacy package first, an absent candidate second: the first in list order names the cause.
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/legacy:2", "example.com/gone:1"]),
            None,
        );
        succ_seed_legacy(&data, "example.com/legacy:2", "");
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let check = manager.check_chain().await.unwrap();
        let Some(SuccessorOffer::Unreadable { cause, .. }) = check.successor else {
            panic!("a legacy package is unreadable: {check:?}");
        };
        assert_eq!(
            ocx_exit::ClassifyExitCode::classify(&*cause),
            Some(ocx_exit::ExitCode::DataError)
        );
        assert!(cause.to_string().contains("example.com/legacy:2"), "{cause}");
    }

    /// A blocked candidate outranks a failed one in either list order: the move exits 82, never the failure's code.
    #[tokio::test]
    async fn a_blocked_candidate_outranks_a_failed_one_in_either_order() {
        for sources in [
            ["example.com/gone:1", "example.com/new:2"],
            ["example.com/new:2", "example.com/gone:1"],
        ] {
            let data = StubTransportData::new();
            seed(&data, "example.com/root:1", &successor(&sources), None);
            seed(&data, "example.com/new:2", SUCC_BLOCKED, None);
            let (_dir, manager) = host_manager(&data, "example.com/root:1");

            let check = manager.check_chain().await.unwrap();
            assert!(
                matches!(check.successor, Some(SuccessorOffer::Blocked { ref source, .. }) if source == "example.com/new:2"),
                "{sources:?}: {check:?}"
            );
            let outcome = manager.upgrade(UpgradeMode::Move, &NoRuleSourceSync).await.unwrap();
            assert!(
                matches!(outcome, UpgradeOutcome::Blocked { .. }),
                "{sources:?}: {outcome:?}"
            );
        }
    }

    /// The failing command prints the cause through anyhow's `{:#}` walk, which shows every link of `source()`: the
    /// kept-chain sentence must appear once, not once for the wrapper and once for the error inside it.
    #[test]
    fn an_unreadable_successor_states_the_kept_chain_once() {
        let cause = SuccessorCause::new(
            "example.com/next:2",
            DocumentError::ArtifactUnexpected {
                reference: "example.com/next:2".into(),
                detail: "the chain would not load (x); the previous configuration chain is kept".into(),
            }
            .into(),
        );
        let rendered = format!("{:#}", anyhow::Error::new(cause));
        assert_eq!(
            rendered.matches("the previous configuration chain is kept").count(),
            1,
            "{rendered}"
        );
    }

    /// The background refresh is no command: an unreadable successor never fails it, and it still throttles.
    #[tokio::test]
    async fn the_tick_with_an_unreadable_successor_logs_throttles_and_reports_no_failure() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &successor(&["example.com/gone:1"]),
            Some("1.0.0"),
        );
        let (_dir, manager) = host_manager(&data, "example.com/root:1");
        let host_seed = manager.chain_host().unwrap().seed.clone();
        let marker = manager.file_structure.state.managed_config().refresh_marker();
        assert!(!marker.exists(), "setup: no marker before the tick");

        let outcome = manager.check_managed_config_refresh(&host_seed).await;

        assert!(
            matches!(
                outcome,
                super::super::managed_config::ManagedConfigRefreshOutcome::Applied { .. }
            ),
            "{outcome:?}"
        );
        assert!(marker.exists(), "the tick must touch the throttle marker");
    }
}
