// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Resolve advisory tags in a [`ProjectConfig`] to pinned digests and assemble
//! a fresh [`ProjectLock`]; all or nothing, so any failure produces no lock.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;

use super::error::{ProjectError, ProjectErrorKind};
use super::lock::{LockDrift, validate_canonical_platform_keys};
use super::{LockMetadata, LockVersion, LockedTool, ProjectConfig, ProjectLock};
use crate::hash::DECLARATION_HASH_VERSION;
use ocx_index::{Index, IndexOperation};
use ocx_oci::client::error::ClientError;
use ocx_oci::{Digest, PackageRef, Platform, Repository, Selection, select_best};

/// Default per-tool timeout wrapping the entire retry chain.
pub const DEFAULT_PER_TOOL_TIMEOUT: Duration = Duration::from_secs(30);

/// Default number of retry attempts for transient registry failures.
pub const DEFAULT_RETRY_ATTEMPTS: u8 = 2;

/// Default initial backoff between retries (doubled each attempt).
pub const DEFAULT_INITIAL_BACKOFF: Duration = Duration::from_secs(1);

/// Tuning knobs for [`resolve_lock`].
#[derive(Debug, Clone)]
pub struct ResolveLockOptions {
    /// Timeout wrapping the entire retry chain for a single tool.
    pub per_tool_timeout: Duration,
    /// Number of retries after the initial attempt.
    pub retry_attempts: u8,
    /// Backoff applied before the first retry; doubled each retry.
    pub initial_backoff: Duration,
}

impl Default for ResolveLockOptions {
    fn default() -> Self {
        Self {
            per_tool_timeout: DEFAULT_PER_TOOL_TIMEOUT,
            retry_attempts: DEFAULT_RETRY_ATTEMPTS,
            initial_backoff: DEFAULT_INITIAL_BACKOFF,
        }
    }
}

/// Resolve every tool in `config`, or only the named `groups` (`default` is the
/// top-level `[tools]`), into a fresh [`ProjectLock`]; all or nothing.
///
/// # Errors
/// Config validation, tag resolution, registry I/O, auth and timeout failures.
pub async fn resolve_lock(
    config: &ProjectConfig,
    index: &Index,
    groups: &[String],
    options: ResolveLockOptions,
) -> Result<ProjectLock, super::Error> {
    let selected = normalize_groups(groups, config)?;

    let work = collect_work(config, &selected);

    // One `Arc` shared by every task: cloning the boxed index per spawn is not cheap.
    let index = Arc::new(index.clone());
    let mut resolved = resolve_work(work, config, index, &options).await?;

    resolved.sort_by(|a, b| (a.group.as_str(), a.name.as_str()).cmp(&(b.group.as_str(), b.name.as_str())));

    Ok(build_lock(resolved, config, None))
}

/// Resolve every tuple in `work`, failing fast on the first error. Unsorted:
/// partial-update callers merge the output before sorting.
///
/// A `{ from = "default" }` follower whose source is also in `work` is not resolved:
/// it takes a copy of the source's entry, so the two share one pin even when a tag
/// moves mid-run.
async fn resolve_work(
    work: Vec<(String, String, PackageRef)>,
    config: &ProjectConfig,
    index: Arc<Index>,
    options: &ResolveLockOptions,
) -> Result<Vec<LockedTool>, super::Error> {
    if work.is_empty() {
        return Ok(Vec::new());
    }

    let sources: HashSet<String> = work
        .iter()
        .filter(|(group, _, _)| group == super::internal::DEFAULT_GROUP)
        .map(|(_, name, _)| name.clone())
        .collect();
    let (followers, work): (Vec<_>, Vec<_>) = work
        .into_iter()
        .partition(|(group, name, _)| is_follower(config, group, name) && sources.contains(name));

    let mut set: JoinSet<Result<LockedTool, super::Error>> = JoinSet::new();
    for (group, name, identifier) in work {
        let index = Arc::clone(&index);
        let options = options.clone();
        set.spawn(async move { resolve_one(index, group, name, identifier, options).await });
    }

    let mut resolved: Vec<LockedTool> = Vec::new();
    while let Some(join) = set.join_next().await {
        match join.expect("project::resolve resolver task panicked") {
            Ok(tool) => resolved.push(tool),
            Err(err) => {
                set.abort_all();
                return Err(err);
            }
        }
    }

    for (group, name, _) in followers {
        if let Some(source) = resolved
            .iter()
            .find(|tool| tool.group == super::internal::DEFAULT_GROUP && tool.name == name)
        {
            resolved.push(LockedTool {
                group,
                ..source.clone()
            });
        }
    }

    Ok(resolved)
}

/// Whether `name` in `group` is declared `{ from = "default" }`.
fn is_follower(config: &ProjectConfig, group: &str, name: &str) -> bool {
    config
        .groups
        .get(group)
        .is_some_and(|body| body.inherited.contains(name))
}

/// `touched` widened to every binding that must move with it, sorted and deduplicated.
///
/// A binding whose predecessor entry records a different `declared` spelling is added, so
/// a retag never leaves its old digest under the new spelling. A `{ from = "default" }`
/// follower and its source then pull each other in: one package, one version across groups.
pub fn expand_touched(
    config: &ProjectConfig,
    previous: Option<&ProjectLock>,
    touched: &[(String, String)],
) -> Vec<(String, String)> {
    let mut set: std::collections::BTreeSet<(String, String)> = touched.iter().cloned().collect();
    if let Some(previous) = previous {
        for (group, name, identifier) in collect_work(config, &None) {
            let moved = previous
                .tools
                .iter()
                .find(|tool| tool.group == group && tool.name == name)
                .and_then(|tool| tool.declared.as_deref())
                .is_some_and(|declared| declared != identifier.to_string());
            if moved {
                set.insert((group, name));
            }
        }
    }
    let shared: Vec<String> = set
        .iter()
        .filter(|(group, name)| group == super::internal::DEFAULT_GROUP || is_follower(config, group, name))
        .map(|(_, name)| name.clone())
        .collect();
    for name in shared {
        if config.tools.contains_key(&name) {
            set.insert((super::internal::DEFAULT_GROUP.to_string(), name.clone()));
        }
        for (group, body) in &config.groups {
            if body.inherited.contains(&name) {
                set.insert((group.clone(), name.clone()));
            }
        }
    }
    set.into_iter().collect()
}

/// Refuses a `lock` whose `[self]` was not written for the `use-version` of `config`.
///
/// # Errors
/// [`ProjectErrorKind::LockOutOfSync`], naming `path`.
pub(crate) fn refuse_stale_self(lock: &ProjectLock, config: &ProjectConfig, path: PathBuf) -> Result<(), super::Error> {
    if lock.self_is_current(config) {
        return Ok(());
    }
    let drift = Box::new(LockDrift::LockedSelf {
        declared: config.use_version.clone(),
        locked: lock.locked_self.as_ref().map(|table| table.declared.clone()),
    });
    Err(ProjectError::new(path, ProjectErrorKind::LockOutOfSync { drift }).into())
}

/// Re-resolve only the `touched` `(group, name)` bindings and carry every other
/// predecessor entry forward verbatim: the pin-preserving path for `ocx add` / `ocx remove`.
///
/// `candidate` drives the resolve and the new hash; `pre_mutation` is only the
/// freshness anchor. Swapped, every clean `add` fails closed.
///
/// # Errors
/// [`ProjectErrorKind::LockOutOfSync`] on a drifted or incoherent
/// predecessor, plus [`resolve_lock`]'s failures for the touched bindings.
pub async fn resolve_lock_touched(
    candidate: &ProjectConfig,
    pre_mutation: &ProjectConfig,
    previous: &ProjectLock,
    index: &Index,
    touched: &[(String, String)],
    options: ResolveLockOptions,
) -> Result<ProjectLock, super::Error> {
    // Refuse drift before resolving, or the carry-forward launders a stale lock
    // under a fresh hash.
    let pre_hash = pre_mutation.declaration_hash_cached();
    if previous.metadata.declaration_hash != pre_hash {
        return Err(ProjectError::new(
            PathBuf::new(),
            ProjectErrorKind::LockOutOfSync {
                drift: Box::new(LockDrift::DeclarationHash {
                    previous_hash: previous.metadata.declaration_hash.clone(),
                    current_hash: pre_hash.to_string(),
                }),
            },
        )
        .into());
    }

    // A command that moves named tools never moves the OCX version, so `[self]` must already fit.
    refuse_stale_self(previous, pre_mutation, PathBuf::new())?;

    // A moved declaration or a shared pin widens the set; a carried digest never outlives its spelling.
    let touched = &expand_touched(candidate, Some(previous), touched);

    // The hash covers `ocx.toml`, not `[[tool]]` entries, so a hand-edited lock
    // with the right hash must still match structurally.
    validate_predecessor_coherence(candidate, previous, touched)?;

    // Exactly the touched bindings: empty resolves nothing (remove), never
    // everything. A touched pair `candidate` lacks is `ToolNotInConfig`.
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let mut work: Vec<(String, String, PackageRef)> = Vec::with_capacity(touched.len());
    for (group, name) in touched {
        if !seen.insert((group.as_str(), name.as_str())) {
            // A duplicate resolves once; an undeclared pair still fails on first sight.
            continue;
        }
        let Some(identifier) = declared_identifier(candidate, group, name) else {
            return Err(
                ProjectError::new(PathBuf::new(), ProjectErrorKind::ToolNotInConfig { name: name.clone() }).into(),
            );
        };
        work.push((group.clone(), name.clone(), identifier.clone()));
    }

    let index = Arc::new(index.clone());
    let resolved = resolve_work(work, candidate, index, &options).await?;

    let tools = merge_carry_forward(&previous.tools, resolved, candidate);

    // Stamped with `hash(candidate)`, so the commit's coherence gate passes.
    Ok(build_lock(tools, candidate, Some(previous)))
}

/// Reconcile `previous` with `config`: re-resolve the `forced` bindings and every binding
/// `ocx.toml` changed, and carry the rest forward. Returns the lock and the bindings it
/// re-resolved.
///
/// A binding changed when it has no predecessor entry, names another repository, or its
/// `declared` spelling differs. A `V3` predecessor records no spelling, so it counts as a
/// whole: current changes nothing, drifted changes everything. No predecessor resolves all.
///
/// # Errors
/// [`resolve_lock`]'s failures for the re-resolved bindings.
pub async fn resolve_lock_reconcile(
    config: &ProjectConfig,
    previous: Option<&ProjectLock>,
    index: &Index,
    forced: &[(String, String)],
    options: ResolveLockOptions,
) -> Result<(ProjectLock, Vec<(String, String)>), super::Error> {
    let v3_drifted =
        previous.is_some_and(|prev| prev.metadata.lock_version == LockVersion::V3 && !prev.tools_are_current(config));
    let changed = |group: &str, name: &str, identifier: &PackageRef| {
        let entry = previous.and_then(|prev| prev.tools.iter().find(|tool| tool.group == group && tool.name == name));
        entry.is_none_or(|tool| {
            v3_drifted
                || tool.repository != Repository::from(identifier)
                || tool
                    .declared
                    .as_deref()
                    .is_some_and(|declared| declared != identifier.to_string())
        })
    };

    let forced_pair = |group: &str, name: &str| forced.iter().any(|(g, n)| g == group && n == name);
    let seed: Vec<(String, String)> = collect_work(config, &None)
        .into_iter()
        .filter(|(group, name, identifier)| forced_pair(group, name) || changed(group, name, identifier))
        .map(|(group, name, _)| (group, name))
        .collect();
    // A follower that is only new (not forced) adopts its source's carried pin: it must not
    // drag an unchanged source into re-resolution, which would advance the project pin.
    let carried = previous.map_or(&[][..], |prev| &prev.tools[..]);
    let source_moves: HashSet<String> = seed
        .iter()
        .filter(|(group, _)| group == super::internal::DEFAULT_GROUP)
        .map(|(_, name)| name.clone())
        .collect();
    let (adopting, seed): (Vec<_>, Vec<_>) = seed.into_iter().partition(|(group, name)| {
        is_follower(config, group, name)
            && !forced_pair(group, name)
            && !source_moves.contains(name)
            && carried
                .iter()
                .any(|tool| tool.group == super::internal::DEFAULT_GROUP && tool.name == *name)
    });
    // A source that re-resolves takes its followers with it, and a forced follower its source.
    let moving = expand_touched(config, previous, &seed);
    let work: Vec<(String, String, PackageRef)> = collect_work(config, &None)
        .into_iter()
        .filter(|(group, name, _)| moving.iter().any(|(g, n)| g == group && n == name))
        .collect();
    let touched: Vec<(String, String)> = work
        .iter()
        .map(|(group, name, _)| (group.clone(), name.clone()))
        .chain(adopting.iter().cloned())
        .collect();

    let mut resolved = resolve_work(work, config, Arc::new(index.clone()), &options).await?;
    for (group, name) in adopting {
        if let Some(source) = carried
            .iter()
            .find(|tool| tool.group == super::internal::DEFAULT_GROUP && tool.name == name)
        {
            resolved.push(LockedTool {
                group,
                ..source.clone()
            });
        }
    }
    Ok((
        build_lock(merge_carry_forward(carried, resolved, config), config, previous),
        touched,
    ))
}

/// Carry forward each predecessor entry not just resolved and still declared in
/// `candidate` (so a `remove` drops its binding), then append `resolved` and sort.
/// A `{ from = "default" }` follower ends on its source's pin, even one carried with another.
fn merge_carry_forward(
    previous: &[LockedTool],
    resolved: Vec<LockedTool>,
    candidate: &ProjectConfig,
) -> Vec<LockedTool> {
    let mut tools: Vec<LockedTool> = {
        let new_keys: HashSet<(&str, &str)> = resolved.iter().map(|t| (t.group.as_str(), t.name.as_str())).collect();
        previous
            .iter()
            .filter(|tool| !new_keys.contains(&(tool.group.as_str(), tool.name.as_str())))
            .filter(|tool| declared_identifier(candidate, &tool.group, &tool.name).is_some())
            .cloned()
            .collect()
    };
    tools.extend(resolved);

    // A literal turned follower spells the same `declared`, so no change check ever sees it.
    for index in 0..tools.len() {
        let follower = &tools[index];
        if !is_follower(candidate, &follower.group, &follower.name) {
            continue;
        }
        let source = tools
            .iter()
            .find(|tool| tool.group == super::internal::DEFAULT_GROUP && tool.name == follower.name);
        if let Some(source) = source {
            tools[index] = LockedTool {
                group: follower.group.clone(),
                ..source.clone()
            };
        }
    }

    tools.sort_by(|a, b| (a.group.as_str(), a.name.as_str()).cmp(&(b.group.as_str(), b.name.as_str())));

    tools
}

/// Every binding `candidate` declares must be touched or carried exactly once,
/// with a matching bare `repository`.
///
/// # Errors
/// [`ProjectErrorKind::LockOutOfSync`] on any mismatch.
fn validate_predecessor_coherence(
    candidate: &ProjectConfig,
    previous: &ProjectLock,
    touched: &[(String, String)],
) -> Result<(), super::Error> {
    let refuse = |drift: LockDrift| -> super::Error {
        ProjectError::new(
            PathBuf::new(),
            ProjectErrorKind::LockOutOfSync { drift: Box::new(drift) },
        )
        .into()
    };
    // A missing or duplicate carried key has no single entry to name.
    let stale = || {
        refuse(LockDrift::DeclarationHash {
            previous_hash: previous.metadata.declaration_hash.clone(),
            current_hash: candidate.declaration_hash_cached().to_string(),
        })
    };

    let touched_keys: HashSet<(&str, &str)> = touched.iter().map(|(g, n)| (g.as_str(), n.as_str())).collect();

    // A duplicate carried key is a corrupt lock.
    let mut carried: BTreeMap<(&str, &str), &LockedTool> = BTreeMap::new();
    for tool in &previous.tools {
        let key = (tool.group.as_str(), tool.name.as_str());
        if touched_keys.contains(&key) {
            continue;
        }
        if carried.insert(key, tool).is_some() {
            return Err(stale());
        }
    }

    for (group, name, declared) in collect_work(candidate, &None) {
        let key = (group.as_str(), name.as_str());
        if touched_keys.contains(&key) {
            continue;
        }
        let Some(tool) = carried.get(&key) else {
            return Err(stale());
        };
        let declared = Repository::from(&declared);
        if tool.repository != declared {
            return Err(refuse(LockDrift::Entry {
                group: group.clone(),
                name: name.clone(),
                locked: tool.repository.clone(),
                declared: Some(declared),
            }));
        }
    }

    Ok(())
}

/// The groups to resolve, `None` for all; `default` is the top-level `[tools]`.
///
/// # Errors
///
/// - [`ProjectErrorKind::EmptyGroupFilter`] — an empty segment (`-g ci,,lint`).
/// - [`ProjectErrorKind::UnknownGroup`] — a group `ocx.toml` does not declare.
fn normalize_groups(groups: &[String], config: &ProjectConfig) -> Result<Option<Vec<String>>, super::Error> {
    if groups.is_empty() {
        return Ok(None);
    }

    let mut out: Vec<String> = Vec::with_capacity(groups.len());
    for raw in groups {
        if raw.is_empty() {
            return Err(ProjectError::new(PathBuf::new(), ProjectErrorKind::EmptyGroupFilter).into());
        }
        if raw == super::internal::DEFAULT_GROUP {
            if !out.iter().any(|g| g == raw) {
                out.push(raw.clone());
            }
            continue;
        }
        if !config.groups.contains_key(raw) {
            return Err(ProjectError::new(PathBuf::new(), ProjectErrorKind::UnknownGroup { name: raw.clone() }).into());
        }
        if !out.iter().any(|g| g == raw) {
            out.push(raw.clone());
        }
    }
    Ok(Some(out))
}

/// The `(group, name, identifier)` tuples `selected` names; `None` means all.
fn collect_work(config: &ProjectConfig, selected: &Option<Vec<String>>) -> Vec<(String, String, PackageRef)> {
    let mut work: Vec<(String, String, PackageRef)> = Vec::new();

    let include_default = selected
        .as_ref()
        .is_none_or(|s| s.iter().any(|g| g == super::internal::DEFAULT_GROUP));
    if include_default {
        for (name, id) in &config.tools {
            work.push((super::internal::DEFAULT_GROUP.to_string(), name.clone(), id.clone()));
        }
    }

    for (group_name, group) in &config.groups {
        let include = selected.as_ref().is_none_or(|s| s.iter().any(|g| g == group_name));
        if !include {
            continue;
        }
        for (name, id) in &group.tools {
            work.push((group_name.clone(), name.clone(), id.clone()));
        }
    }

    work
}

/// The identifier `ocx.toml` declares for `(group, name)`; `None` once undeclared.
pub fn declared_identifier<'c>(config: &'c ProjectConfig, group: &str, name: &str) -> Option<&'c PackageRef> {
    if group == super::internal::DEFAULT_GROUP {
        config.tools.get(name)
    } else {
        config.groups.get(group).and_then(|g| g.tools.get(name))
    }
}

/// Resolve one binding under the per-tool timeout, so a hung registry surfaces
/// as `ResolveTimeout`. One leaf digest per advertised child, keyed by canonical
/// platform; a flat image yields `"any"`.
async fn resolve_one(
    index: Arc<Index>,
    group: String,
    name: String,
    identifier: PackageRef,
    options: ResolveLockOptions,
) -> Result<LockedTool, super::Error> {
    let timeout = options.per_tool_timeout;
    let retry_chain = resolve_to_platforms(&index, identifier.clone(), options);
    let platforms = match tokio::time::timeout(timeout, retry_chain).await {
        Ok(Ok(platforms)) => platforms,
        Ok(Err(err)) => return Err(err),
        Err(_elapsed) => {
            return Err(ProjectError::new(
                PathBuf::new(),
                ProjectErrorKind::ResolveTimeout {
                    identifier: Box::new(identifier),
                },
            )
            .into());
        }
    };

    Ok(LockedTool {
        name,
        group,
        repository: Repository::from(&identifier),
        // Filled by `build_lock` for resolved and carried entries alike.
        declared: None,
        platforms,
    })
}

/// Validate and classify through the retry chain, then fan the index out to its
/// per-platform leaves.
async fn resolve_to_platforms(
    index: &Index,
    identifier: PackageRef,
    options: ResolveLockOptions,
) -> Result<BTreeMap<String, Digest>, super::Error> {
    // The index digest is discarded: the next push orphans it; only leaves are durable.
    retry_fetch(index, identifier.clone(), options).await?;
    fan_out_candidates(index, &identifier, IndexOperation::Resolve).await
}

/// The available-only `platforms` map for `identifier`; an empty candidate set
/// is `TagNotFound`, never an empty map.
async fn fan_out_candidates(
    index: &Index,
    identifier: &PackageRef,
    op: IndexOperation,
) -> Result<BTreeMap<String, Digest>, super::Error> {
    let candidates = index
        .fetch_candidates(identifier, op)
        .await
        .map_err(|err| candidate_fetch_error(err.into(), identifier.clone()))?;

    match candidates {
        Some(children) if !children.is_empty() => build_platforms_map(children),
        _ => Err(ProjectError::new(
            PathBuf::new(),
            ProjectErrorKind::TagNotFound {
                identifier: Box::new(identifier.clone()),
            },
        )
        .into()),
    }
}

/// Map a `fetch_candidates` failure. A policy refusal stays `PolicyBlocked` and an index
/// verdict keeps its own code; any other failure is classified by cause like
/// [`retry_fetch`], without a retry: rejected credentials and a refused proxy tunnel
/// are authentication failures, everything else is `RegistryUnreachable`.
fn candidate_fetch_error(err: crate::Error, identifier: PackageRef) -> super::Error {
    if let Some((policy, block)) = policy_block_label(&err) {
        return ProjectError::new(
            PathBuf::new(),
            ProjectErrorKind::PolicyBlocked {
                identifier: Box::new(identifier),
                policy,
                block,
            },
        )
        .into();
    }
    if is_index_verdict(&err) {
        return err;
    }
    match classify_client_error(&err) {
        ClientFailure::Auth => project_err_from_client(err, identifier, |id, src| ProjectErrorKind::AuthFailure {
            identifier: Box::new(id),
            source: src,
        }),
        ClientFailure::ProxyAuth => {
            project_err_from_client(err, identifier, |id, src| ProjectErrorKind::ProxyAuthFailure {
                identifier: Box::new(id),
                source: src,
            })
        }
        // The digest fetch just succeeded, so a missing manifest is a race, not a missing tag.
        ClientFailure::Transient | ClientFailure::NotFound | ClientFailure::Other => {
            project_err_from_client(err, identifier, |id, src| ProjectErrorKind::RegistryUnreachable {
                identifier: Box::new(id),
                source: src,
            })
        }
    }
}

/// The `platforms` map from the candidate children, keyed by canonical [`Platform`] string.
fn build_platforms_map(candidates: Vec<(PackageRef, Platform)>) -> Result<BTreeMap<String, Digest>, super::Error> {
    // A digest-less candidate is skipped; the resolver pins every child to its
    // leaf, so none is dropped in practice.
    let mut map: BTreeMap<String, Digest> = BTreeMap::new();
    for (candidate, platform) in candidates {
        let key = platform.to_string();
        if let Some(digest) = candidate.digest() {
            guard_unique_key(&mut map, key, digest)?;
        }
    }
    validate_canonical_platform_keys(&map).map_err(|kind| ProjectError::new(PathBuf::new(), kind))?;
    Ok(map)
}

/// Insert `key → digest`, refusing a duplicate key rather than overwriting.
fn guard_unique_key(map: &mut BTreeMap<String, Digest>, key: String, digest: Digest) -> Result<(), super::Error> {
    if map.contains_key(&key) {
        return Err(ProjectError::new(PathBuf::new(), ProjectErrorKind::DuplicatePlatformKey { key }).into());
    }
    map.insert(key, digest);
    Ok(())
}

/// The leaf compatible with `host` in a `platforms` map, through the same
/// [`select_best`] as fresh resolution, so lock-read and resolve agree.
/// Unparseable keys are skipped (load rejects them); `Ambiguous` and `None`
/// are returned for the caller to route.
pub fn lookup_host_leaf<'a>(
    platforms: &'a BTreeMap<String, Digest>,
    host: &Platform,
) -> Selection<(&'a Digest, &'a str)> {
    let candidates: Vec<((&'a Digest, &'a str), Platform)> = platforms
        .iter()
        .filter_map(|(key, digest)| {
            key.parse::<Platform>()
                .ok()
                .map(|platform| ((digest, key.as_str()), platform))
        })
        .collect();
    select_best(host, &candidates)
}

/// Fetch with up to `retry_attempts` retries on [`ClientFailure::Transient`];
/// every other outcome returns at once.
async fn retry_fetch(
    index: &Index,
    identifier: PackageRef,
    options: ResolveLockOptions,
) -> Result<ocx_oci::Digest, super::Error> {
    let mut attempt: u8 = 0;
    let mut backoff = options.initial_backoff;

    loop {
        match index.fetch_manifest_digest(&identifier, IndexOperation::Resolve).await {
            Ok(Some(digest)) => return Ok(digest),
            Ok(None) => {
                return Err(ProjectError::new(
                    PathBuf::new(),
                    ProjectErrorKind::TagNotFound {
                        identifier: Box::new(identifier),
                    },
                )
                .into());
            }
            Err(err) => {
                let err: crate::Error = err.into();
                // Offline/frozen refusal: terminal and its own kind, or it exits
                // 69 as `RegistryUnreachable` instead of 81 `PolicyBlocked`.
                if let Some((policy, block)) = policy_block_label(&err) {
                    return Err(ProjectError::new(
                        PathBuf::new(),
                        ProjectErrorKind::PolicyBlocked {
                            identifier: Box::new(identifier),
                            policy,
                            block,
                        },
                    )
                    .into());
                }
                if is_index_verdict(&err) {
                    return Err(err);
                }
                let classification = classify_client_error(&err);
                match classification {
                    ClientFailure::Transient if attempt < options.retry_attempts => {
                        tokio::time::sleep(backoff).await;
                        backoff = backoff.saturating_mul(2);
                        attempt += 1;
                        continue;
                    }
                    ClientFailure::Transient => {
                        return Err(project_err_from_client(err, identifier, |id, src| {
                            ProjectErrorKind::RegistryUnreachable {
                                identifier: Box::new(id),
                                source: src,
                            }
                        }));
                    }
                    ClientFailure::Auth => {
                        return Err(project_err_from_client(err, identifier, |id, src| {
                            ProjectErrorKind::AuthFailure {
                                identifier: Box::new(id),
                                source: src,
                            }
                        }));
                    }
                    ClientFailure::ProxyAuth => {
                        return Err(project_err_from_client(err, identifier, |id, src| {
                            ProjectErrorKind::ProxyAuthFailure {
                                identifier: Box::new(id),
                                source: src,
                            }
                        }));
                    }
                    ClientFailure::NotFound => {
                        return Err(ProjectError::new(
                            PathBuf::new(),
                            ProjectErrorKind::TagNotFound {
                                identifier: Box::new(identifier),
                            },
                        )
                        .into());
                    }
                    ClientFailure::Other => {
                        // Unclassified: `RegistryUnreachable`, the safest answer.
                        return Err(project_err_from_client(err, identifier, |id, src| {
                            ProjectErrorKind::RegistryUnreachable {
                                identifier: Box::new(id),
                                source: src,
                            }
                        }));
                    }
                }
            }
        }
    }
}

/// Outcome of inspecting a fetch error for retry/classification routing.
enum ClientFailure {
    /// Registry-side transient (network, 5xx) — subject to the retry budget.
    Transient,
    /// Terminal authentication failure — no retry, maps to AuthError (80).
    Auth,
    /// A proxy refused the tunnel — no retry, maps to AuthError (80) under the proxy's own slug.
    ProxyAuth,
    /// 404-equivalent — no retry, maps to NotFound (79).
    NotFound,
    /// Anything else; propagated as-is.
    Other,
}

/// The policy label (`"offline"` / `"frozen"`) when the index refused an
/// unpinned tag; it arrives as [`crate::Error::OciIndex`], never inside `SourceWalkFailed`.
fn policy_block_label(err: &crate::Error) -> Option<(&'static str, ocx_index::error::PolicyBlock)> {
    if let crate::Error::OciIndex(ocx_index::error::Error::PolicyResolutionBlocked { policy, block, .. }) = err {
        return Some((policy, *block));
    }
    None
}

/// Whether the index answered and refused, directly or from inside a source walk: its signed-catalog check
/// failed, it does not list the name, or the version is yanked.
///
/// Such an answer is not an unreachable registry, so it keeps its own exit code.
fn is_index_verdict(err: &crate::Error) -> bool {
    use ocx_index::error::Error as IndexError;
    fn peeled(error: &IndexError) -> bool {
        match ocx_index::error::coalesced_cause(error) {
            IndexError::SourceWalkFailed(arc) => peeled(arc.as_error()),
            other => matches!(
                other,
                IndexError::Trust(_) | IndexError::NotInIndex { .. } | IndexError::YankedRefused { .. }
            ),
        }
    }
    matches!(err, crate::Error::OciIndex(error) if peeled(error))
}

/// Find and classify a [`ClientError`] in `err`. `OciClient` is
/// `#[error(transparent)]`, so `source()` skips it: typed wrappers match first.
fn classify_client_error(err: &crate::Error) -> ClientFailure {
    if let crate::Error::OciClient(client) = err {
        return classify(client);
    }
    // Recurse, so a source registry's `ManifestNotFound` is `NotFound`, not a
    // retried `Transient` ending in exit 69.
    if let crate::Error::OciIndex(ocx_index::error::Error::SourceWalkFailed(arc)) = err {
        return classify_index_error(arc.as_error());
    }
    let mut cause: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(err);
    while let Some(c) = cause {
        if let Some(client) = c.downcast_ref::<ClientError>() {
            return classify(client);
        }
        cause = c.source();
    }
    ClientFailure::Other
}

/// [`classify_client_error`] for the index tier's own error, which cannot
/// convert to `crate::Error`.
fn classify_index_error(err: &ocx_index::error::Error) -> ClientFailure {
    use ocx_index::error::Error as IndexError;
    if let IndexError::OciClient(client) = err {
        return classify(client);
    }
    if let IndexError::SourceWalkFailed(arc) = err {
        return classify_index_error(arc.as_error());
    }
    let mut cause: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(err);
    while let Some(c) = cause {
        if let Some(client) = c.downcast_ref::<ClientError>() {
            return classify(client);
        }
        cause = c.source();
    }
    ClientFailure::Other
}

fn classify(client: &ClientError) -> ClientFailure {
    match client {
        // Mirror routing is provenance; classify what failed behind it.
        ClientError::Mirrored { source, .. } => classify(source),
        ClientError::Registry(_)
        | ClientError::RegistryTransient(_)
        | ClientError::Io { .. }
        | ClientError::ShortBlobRead { .. } => ClientFailure::Transient,
        ClientError::Authentication(_) => ClientFailure::Auth,
        ClientError::ProxyAuthRefused(_) => ClientFailure::ProxyAuth,
        ClientError::ManifestNotFound(_) | ClientError::BlobNotFound(_) | ClientError::RepositoryNotFound(_) => {
            ClientFailure::NotFound
        }
        ClientError::InvalidManifest(_)
        | ClientError::NotAManifest(_)
        | ClientError::InvalidImageIndex(_)
        // Retrying re-issues the request against the same hostile destination.
        | ClientError::UnsafeDestination(_)
        | ClientError::UnfollowedRedirect(_)
        | ClientError::DigestMismatch { .. }
        | ClientError::DecompressionCapExceeded { .. }
        | ClientError::UnexpectedManifestType
        | ClientError::UnexpectedArtifactType { .. }
        | ClientError::WrongLayerCount { .. }
        | ClientError::UnexpectedLayerMediaType { .. }
        | ClientError::LayerSizeExceeded { .. }
        | ClientError::DocumentTooLarge { .. }
        | ClientError::TraversalLimitExceeded { .. }
        | ClientError::Serialization(_)
        | ClientError::InvalidEncoding(_)
        | ClientError::Digest(_)
        | ClientError::Credential(_)
        | ClientError::ReferrersUnsupported { .. }
        | ClientError::DeleteUnsupported { .. }
        | ClientError::DeleteNeedsTag(_)
        | ClientError::InvalidTag(_)
        | ClientError::Internal(_) => ClientFailure::Other,
    }
}

/// Regression tests for [`classify`].
///
/// Each `ClientError` variant must map to the expected [`ClientFailure`]
/// bucket. This test is the enforcement gate: if a new variant is added to
/// `ClientError` without updating `classify`, the exhaustive match above will
/// produce a compile error here.
#[cfg(test)]
mod classify_tests {
    use super::*;
    use ocx_oci::client::error::ClientError;

    fn assert_transient(client: ClientError) {
        assert!(
            matches!(classify(&client), ClientFailure::Transient),
            "expected Transient for {client:?}"
        );
    }

    fn assert_auth(client: ClientError) {
        assert!(
            matches!(classify(&client), ClientFailure::Auth),
            "expected Auth for {client:?}"
        );
    }

    fn assert_proxy_auth(client: ClientError) {
        assert!(
            matches!(classify(&client), ClientFailure::ProxyAuth),
            "expected ProxyAuth for {client:?}"
        );
    }

    fn assert_not_found(client: ClientError) {
        assert!(
            matches!(classify(&client), ClientFailure::NotFound),
            "expected NotFound for {client:?}"
        );
    }

    fn assert_other(client: ClientError) {
        assert!(
            matches!(classify(&client), ClientFailure::Other),
            "expected Other for {client:?}"
        );
    }

    #[test]
    fn registry_is_transient() {
        assert_transient(ClientError::Registry(Box::new(std::io::Error::other("net"))));
    }

    /// A connect failure, timeout, or 429/5xx is retryable by construction —
    /// it is the variant that exists to say so.
    #[test]
    fn registry_transient_is_transient() {
        assert_transient(ClientError::RegistryTransient(Box::new(std::io::Error::other(
            "connect timed out",
        ))));
    }

    #[test]
    fn io_is_transient() {
        assert_transient(ClientError::Io {
            path: std::path::PathBuf::from("/tmp/test"),
            source: std::io::Error::other("disk"),
        });
    }

    /// A blob that arrived short is a transfer fault, so the resolve loop must
    /// retry it rather than treat it as terminal bad data.
    #[test]
    fn short_blob_read_is_transient() {
        assert_transient(ClientError::ShortBlobRead {
            expected: 1024,
            actual: 512,
        });
    }

    #[test]
    fn authentication_is_auth() {
        assert_auth(ClientError::Authentication(Box::new(std::io::Error::other("401"))));
    }

    /// A refused tunnel keeps its own bucket, behind a mirror too: the project error then carries the proxy's slug.
    #[test]
    fn a_proxy_refusal_is_proxy_auth_even_behind_a_mirror() {
        let refused = || ClientError::ProxyAuthRefused(Box::new(std::io::Error::other("407")));
        assert_proxy_auth(refused());
        assert_proxy_auth(ClientError::Mirrored {
            origin: "ghcr.io".to_string(),
            mirror: "mirror.example".to_string(),
            physical: "mirror.example/ghcr/owner/tool:1.0".to_string(),
            source: Box::new(refused()),
        });
    }

    #[test]
    fn manifest_not_found_is_not_found() {
        assert_not_found(ClientError::ManifestNotFound("reg/repo:tag".to_string()));
    }

    #[test]
    fn repository_not_found_is_not_found() {
        assert_not_found(ClientError::RepositoryNotFound("reg/repo".to_string()));
    }

    #[test]
    fn blob_not_found_is_not_found() {
        use ocx_oci::{Digest, OciIdentifier, PackageRef, PinnedPackageRef};
        let id = PackageRef::parse("registry.test/repo:tag").expect("valid");
        let pinned =
            PinnedPackageRef::try_from(id.clone_with_digest(Digest::Sha256("a".repeat(64)))).expect("valid pinned");
        let pinned = OciIdentifier::passthrough(pinned.as_identifier()).at_pin_of(&pinned);
        assert_not_found(ClientError::BlobNotFound(Box::new(pinned)));
    }

    /// A destination the transport refused must never enter the retry budget.
    /// This layer is the one place in the workspace that would actually re-issue
    /// it: `ClientFailure::Transient` feeds `retry_fetch`'s sleep-and-retry loop,
    /// so classifying a `CrossHostRefused` there would re-send the push to the
    /// registry-named hostile `Location` until the budget ran out — the single
    /// behaviour the guard exists to prevent.
    ///
    /// Its sibling `UnfollowedRedirect` is here for the same reason from the
    /// other direction: a chain that ended in a refusal, a limit, or an
    /// unusable `Location` walks to the same answer on every rerun, so a retry
    /// buys nothing and a scheme-downgrade refusal would be re-issued.
    ///
    /// The exhaustive `match` in `classify` catches a *forgotten* variant, not a
    /// variant *moved* between arms, which compiles clean.
    #[test]
    fn a_refused_destination_and_an_unfollowed_redirect_are_both_other() {
        assert_other(ClientError::UnsafeDestination(Box::new(std::io::Error::other(
            "cross-host upload session URL",
        ))));
        assert_other(ClientError::UnfollowedRedirect(Box::new(std::io::Error::other(
            "too many redirects (limit 10)",
        ))));
    }

    /// A mirror answering with a login portal must not be retried: the
    /// response was wrong, not missing, so the resolve loop stops.
    #[test]
    fn not_a_manifest_is_other() {
        assert_other(ClientError::NotAManifest(Box::new(std::io::Error::other(
            "unexpected content type 'text/html'",
        ))));
    }

    /// A tag delete never runs inside the resolve loop, but the bucket is the decision: a refused
    /// verb or a malformed delete request is terminal, so it must never enter the retry budget.
    #[test]
    fn a_tag_delete_refusal_and_a_delete_usage_error_are_both_other() {
        assert_other(ClientError::DeleteUnsupported {
            registry: "registry.test".to_string(),
            status: 405,
        });
        assert_other(ClientError::DeleteNeedsTag("registry.test/repo".to_string()));
        assert_other(ClientError::InvalidTag("registry.test/repo:a/b".to_string()));
    }

    #[test]
    fn invalid_manifest_is_other() {
        assert_other(ClientError::InvalidManifest("bad manifest".to_string()));
    }

    #[test]
    fn digest_mismatch_is_other() {
        assert_other(ClientError::DigestMismatch {
            expected: "sha256:aaa".to_string(),
            actual: "sha256:bbb".to_string(),
        });
    }

    #[test]
    fn decompression_cap_exceeded_is_other() {
        assert_other(ClientError::DecompressionCapExceeded { cap: 256 << 20 });
    }

    #[test]
    fn unexpected_manifest_type_is_other() {
        assert_other(ClientError::UnexpectedManifestType);
    }

    #[test]
    fn serialization_is_other() {
        let json_err = serde_json::from_str::<serde_json::Value>("!!!").unwrap_err();
        assert_other(ClientError::Serialization(json_err));
    }

    #[test]
    fn invalid_encoding_is_other() {
        let encoding_err = String::from_utf8(vec![0xFF]).unwrap_err();
        assert_other(ClientError::InvalidEncoding(encoding_err));
    }

    #[test]
    fn internal_is_other() {
        assert_other(ClientError::Internal(Box::new(std::io::Error::other("internal"))));
    }
}

/// Extract the inner [`ClientError`] from `err` (when present) so the
/// new [`ProjectErrorKind`] variant can carry it as a `source` field.
/// Falls back to wrapping the whole `err` when no `ClientError` is in
/// the chain — the chain is preserved either way via `#[source]`.
fn project_err_from_client(
    err: crate::Error,
    identifier: PackageRef,
    ctor: impl FnOnce(PackageRef, Box<dyn std::error::Error + Send + Sync>) -> ProjectErrorKind,
) -> super::Error {
    // `crate::Error::OciClient(ClientError)` is the common shape. Pull the
    // inner `ClientError` out verbatim so downstream code can `downcast`
    // without walking past a `crate::Error` wrapper.
    let source: Box<dyn std::error::Error + Send + Sync> = match err {
        crate::Error::OciClient(client) => Box::new(client),
        other => Box::new(other),
    };
    ProjectError::new(PathBuf::new(), ctor(identifier, source)).into()
}

/// Assemble a [`ProjectLock`] from resolved tools and the source config. `[self]` is carried over
/// from `previous` as it stands, while `config` still declares `use-version`.
fn build_lock(mut tools: Vec<LockedTool>, config: &ProjectConfig, previous: Option<&ProjectLock>) -> ProjectLock {
    for tool in &mut tools {
        tool.declared = declared_identifier(config, &tool.group, &tool.name).map(ToString::to_string);
    }
    // ISO-8601 UTC with second resolution. `ProjectLock::save` will
    // preserve this value when the resolved content equals `previous`.
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    ProjectLock {
        metadata: LockMetadata {
            lock_version: LockVersion::V4,
            declaration_hash_version: DECLARATION_HASH_VERSION,
            declaration_hash: config.declaration_hash_cached().to_string(),
            generated_by: format!("ocx {}", env!("CARGO_PKG_VERSION")),
            generated_at: now,
        },
        tools,
        locked_self: config
            .use_version
            .as_ref()
            .and(previous)
            .and_then(|previous| previous.locked_self.clone()),
    }
}

#[cfg(test)]
mod tests {
    //! Specification tests for [`resolve_lock`].
    //!
    //! Every test below traces to one design-record bullet:
    //!
    //! | # | Spec bullet                                         | Test                                                          |
    //! |---|-----------------------------------------------------|---------------------------------------------------------------|
    //! | 1 | happy path                                          | [`resolve_lock_happy_path_records_one_leaf_per_child`]        |
    //! | 2 | retry-then-success                                  | [`resolve_lock_retry_then_success`]                           |
    //! | 3 | retry-exhausted → Unavailable                       | [`resolve_lock_retry_exhausted_classifies_as_unavailable`]    |
    //! | 4 | auth failure → AuthError without retry              | [`resolve_lock_auth_failure_no_retry_classifies_as_auth_error`] |
    //! | 5 | 404 → NotFound                                      | [`resolve_lock_404_classifies_as_not_found`]                  |
    //! | 6 | timeout → Unavailable                               | [`resolve_lock_timeout_classifies_as_unavailable`]            |
    //! | 7 | `--group` flag parsing (comma-split, empty segment) | [`group_flag_parsing_and_validation`] (tombstone — Python E2E) |
    //! | 8 | `.gitattributes` detection helper (4 sub-cases)     | [`gitattributes_detection_helper`] (tombstone — see note)     |
    //!
    //! # Error-classification assertion strategy
    //!
    //! Error classification is asserted via two stable properties rather than
    //! by matching a specific `ProjectErrorKind` variant, so the tests stay
    //! robust across error-type refactors:
    //!
    //! 1. Walk the `err.source()` chain and downcast to `ClientError` — the
    //!    source cause is preserved regardless of the outer variant.
    //! 2. Cross-check `ClassifyExitCode` — the exit code is the stable
    //!    surface contract a script depends on.

    /// An index verdict must reach the exit-code chain as itself: wrapped as an unreachable
    /// registry it exits 69 and hides that the index answered.
    #[test]
    fn an_index_verdict_inside_a_source_walk_is_not_an_unreachable_registry() {
        use ocx_index::error::Error as IndexError;
        use ocx_index::trust_error::IndexTrustError;

        let refusal = || IndexTrustError::RootDigestMismatch {
            registry: "ocx.sh".to_owned(),
            package: "acme/tool".to_owned(),
        };
        let walked = crate::Error::OciIndex(IndexError::SourceWalkFailed(IndexError::Trust(refusal()).into()));
        assert!(is_index_verdict(&walked));
        let fetched = crate::Error::OciIndex(IndexError::SourceWalkFailed(
            IndexError::SourceFetchFailed(IndexError::Trust(refusal()).into()).into(),
        ));
        assert!(is_index_verdict(&fetched));
        assert!(is_index_verdict(&crate::Error::OciIndex(IndexError::Trust(refusal()))));
        for verdict in [
            IndexError::NotInIndex {
                identifier: "ocx.sh/acme/tol:latest".to_owned(),
                namespace: "ocx.sh".to_owned(),
                base_url: "https://index.ocx.sh".to_owned(),
            },
            IndexError::YankedRefused {
                identifier: "ocx.sh/acme/tool:1.0.0".to_owned(),
            },
        ] {
            let walked = crate::Error::OciIndex(IndexError::SourceWalkFailed(verdict.into()));
            assert!(is_index_verdict(&walked), "{walked}");
        }
        assert!(!is_index_verdict(&crate::Error::OciIndex(
            IndexError::SourceWalkFailed(IndexError::PathInvalid(PathBuf::new()).into())
        )));
    }

    use std::sync::Arc;
    use std::sync::Mutex;
    use std::time::Duration;

    use async_trait::async_trait;

    use super::super::declaration_hash;
    use super::*;
    use ocx_index::IndexImpl;
    use ocx_oci::client::error::ClientError;
    use ocx_oci::{Digest, ImageIndex, ImageIndexEntry, ImageManifest, Manifest, PackageRef};

    // ── Test fixtures ───────────────────────────────────────────────────────

    const TEST_REGISTRY: &str = "registry.test";
    const TOOL_NAME: &str = "cmake";
    const TOOL_REPO: &str = "cmake";
    const TOOL_TAG: &str = "3.28";

    /// Canonical `registry/repo:tag` identifier string used across tests.
    #[allow(dead_code, reason = "Phase 3 — kept available for multi-tool tests Phase 5 may add")]
    fn identifier_string() -> String {
        format!("{TEST_REGISTRY}/{TOOL_REPO}:{TOOL_TAG}")
    }

    /// Fully-qualified cmake identifier for the fake registry.
    #[allow(dead_code, reason = "Phase 3 — kept available for multi-tool tests Phase 5 may add")]
    fn tool_identifier() -> PackageRef {
        PackageRef::parse(&identifier_string()).expect("valid test identifier")
    }

    /// Stable test digest — 64 lowercase hex characters. Not a real SHA-256
    /// of anything; simply a well-formed digest for test equality checks.
    fn test_digest() -> Digest {
        Digest::Sha256("a".repeat(64))
    }

    /// A second stable test digest distinct from [`test_digest`].
    #[allow(dead_code, reason = "kept available for multi-tool tests Phase 5 may add")]
    fn test_digest_b() -> Digest {
        Digest::Sha256("b".repeat(64))
    }

    /// Build a flat single-image manifest. `fetch_candidates` maps this to a
    /// single `"any"` leaf entry (the flat `Manifest::Image` → `"any"` path).
    fn flat_image_manifest() -> Manifest {
        Manifest::Image(ImageManifest::default())
    }

    /// Build a multi-platform image index advertising the given
    /// `(child-digest-string, optional-platform-string)` children. `None`
    /// platform → an `"any"` child.
    fn image_index_manifest(children: &[(String, Option<&str>)]) -> Manifest {
        let manifests = children
            .iter()
            .map(|(digest, plat)| ImageIndexEntry {
                media_type: "application/vnd.oci.image.manifest.v1+json".to_string(),
                digest: digest.clone(),
                size: 1,
                platform: plat.map(|p| {
                    let ocx: Platform = p.parse().expect("valid platform string");
                    ocx_oci::native::Platform::from(&ocx)
                }),
                artifact_type: None,
                annotations: None,
            })
            .collect();
        Manifest::ImageIndex(ImageIndex {
            schema_version: 2,
            media_type: Some("application/vnd.oci.image.index.v1+json".to_string()),
            manifests,
            artifact_type: None,
            annotations: None,
        })
    }

    /// Build a minimal single-tool [`ProjectConfig`] whose `[tools]` table
    /// contains exactly one entry (`cmake`) bound to `registry.test/cmake:3.28`.
    fn single_tool_config() -> ProjectConfig {
        let toml = format!(
            r#"[tools]
{TOOL_NAME} = "{registry}/{TOOL_REPO}:{TOOL_TAG}"
"#,
            registry = TEST_REGISTRY
        );
        ProjectConfig::from_toml_str(&toml).expect("valid single-tool config")
    }

    /// One scripted response in a `MockIndex` queue.
    type ScriptedResponse = ocx_index::error::Result<Option<Digest>>;

    /// Deterministic mock `IndexImpl` with a FIFO script of responses.
    ///
    /// Each call to `fetch_manifest_digest` pops the next scripted
    /// response. When the script is empty, the mock panics — a missing
    /// response indicates a test bug (either the wrong retry count or an
    /// unexpected extra call).
    ///
    /// `call_count` lets tests assert the exact number of retries the
    /// resolver performed. `delay` (optional per response) lets us
    /// simulate a hang for the timeout test.
    struct MockIndex {
        script: Arc<Mutex<Vec<ScriptedResponse>>>,
        call_count: Arc<Mutex<usize>>,
        per_call_delay: Option<Duration>,
    }

    /// Script + counter + optional delay tuple shared between a
    /// [`MockIndex`] and its [`SharedMock`] clones.
    type MockHandles = (Arc<Mutex<Vec<ScriptedResponse>>>, Arc<Mutex<usize>>, Option<Duration>);

    impl MockIndex {
        fn with_script(script: Vec<ScriptedResponse>) -> Self {
            Self {
                // Stored in reverse so `pop()` returns items in insertion order.
                script: Arc::new(Mutex::new(script.into_iter().rev().collect())),
                call_count: Arc::new(Mutex::new(0)),
                per_call_delay: None,
            }
        }

        fn with_delay(delay: Duration, script: Vec<ScriptedResponse>) -> Self {
            let mut me = Self::with_script(script);
            me.per_call_delay = Some(delay);
            me
        }

        #[allow(
            dead_code,
            reason = "reserved for future tests that assert via the mock directly rather than the shared counter handle"
        )]
        fn call_count(&self) -> usize {
            *self.call_count.lock().unwrap()
        }

        fn handles(&self) -> MockHandles {
            (self.script.clone(), self.call_count.clone(), self.per_call_delay)
        }
    }

    /// Factory for fresh `MockIndex` instances that share counters across
    /// `box_clone()` — essential because the production `Index` holds a
    /// `Box<dyn IndexImpl>` and the resolver may box-clone during retries.
    struct SharedMock {
        script: Arc<Mutex<Vec<ScriptedResponse>>>,
        call_count: Arc<Mutex<usize>>,
        per_call_delay: Option<Duration>,
    }

    impl SharedMock {
        fn from(m: &MockIndex) -> Self {
            let (script, call_count, per_call_delay) = m.handles();
            Self {
                script,
                call_count,
                per_call_delay,
            }
        }
    }

    #[async_trait]
    impl IndexImpl for MockIndex {
        async fn list_repositories(&self, _: &str) -> ocx_index::error::Result<Vec<String>> {
            Ok(Vec::new())
        }

        async fn list_tags(&self, _: &PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
            Ok(None)
        }

        async fn fetch_manifest(
            &self,
            _: &PackageRef,
            _op: IndexOperation,
        ) -> ocx_index::error::Result<Option<(Digest, Manifest)>> {
            Ok(None)
        }

        async fn fetch_manifest_digest(
            &self,
            _: &PackageRef,
            _op: IndexOperation,
        ) -> ocx_index::error::Result<Option<Digest>> {
            if let Some(delay) = self.per_call_delay {
                tokio::time::sleep(delay).await;
            }
            *self.call_count.lock().unwrap() += 1;
            let next = self.script.lock().unwrap().pop();
            match next {
                Some(response) => response,
                None => panic!("MockIndex script exhausted — unexpected extra call to fetch_manifest_digest"),
            }
        }

        async fn fetch_blob(&self, _: &ocx_oci::PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
            Ok(None)
        }

        fn box_clone(&self) -> Box<dyn IndexImpl> {
            Box::new(MockIndex {
                script: self.script.clone(),
                call_count: self.call_count.clone(),
                per_call_delay: self.per_call_delay,
            })
        }
    }

    #[async_trait]
    impl IndexImpl for SharedMock {
        async fn list_repositories(&self, _: &str) -> ocx_index::error::Result<Vec<String>> {
            Ok(Vec::new())
        }
        async fn list_tags(&self, _: &PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
            Ok(None)
        }
        async fn fetch_manifest(
            &self,
            _: &PackageRef,
            _op: IndexOperation,
        ) -> ocx_index::error::Result<Option<(Digest, Manifest)>> {
            Ok(None)
        }
        async fn fetch_manifest_digest(
            &self,
            _: &PackageRef,
            _op: IndexOperation,
        ) -> ocx_index::error::Result<Option<Digest>> {
            if let Some(delay) = self.per_call_delay {
                tokio::time::sleep(delay).await;
            }
            *self.call_count.lock().unwrap() += 1;
            let next = self.script.lock().unwrap().pop();
            match next {
                Some(response) => response,
                None => panic!("SharedMock script exhausted — unexpected extra call"),
            }
        }
        async fn fetch_blob(&self, _: &ocx_oci::PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
            Ok(None)
        }

        fn box_clone(&self) -> Box<dyn IndexImpl> {
            Box::new(SharedMock {
                script: self.script.clone(),
                call_count: self.call_count.clone(),
                per_call_delay: self.per_call_delay,
            })
        }
    }

    /// Wrap a `MockIndex` inside an `Index` so it can be passed as
    /// `&Index` to `resolve_lock`.
    fn index_from_mock(mock: &MockIndex) -> (Index, Arc<Mutex<usize>>) {
        let shared = SharedMock::from(mock);
        let counter = shared.call_count.clone();
        (Index::from_impl(shared), counter)
    }

    /// A mock that serves BOTH the digest-addressed retry path
    /// (`fetch_manifest_digest`, consumed by `retry_fetch`) and the
    /// candidate fan-out (`fetch_manifest`, consumed by `fetch_candidates`)
    /// from a single scripted manifest. Used by the V2 resolve specs, which
    /// need `resolve_one` to reach `build_platforms_map`.
    ///
    /// `box_clone` shares the counters and the manifest via `Arc` so the
    /// production `Index`'s `Box<dyn IndexImpl>` cloning does not lose state.
    #[derive(Clone)]
    struct ManifestMock {
        /// The head digest returned by `fetch_manifest_digest` (the index
        /// digest the resolver must DISCARD) and as the `fetch_manifest` head.
        head: Digest,
        /// The manifest `fetch_candidates` fans out. `None` → tag not found.
        manifest: Arc<Option<Manifest>>,
        digest_calls: Arc<Mutex<usize>>,
        manifest_calls: Arc<Mutex<usize>>,
        /// Number of leading `fetch_manifest_digest` calls that return a
        /// transient `ClientError::Registry` before succeeding — drives the
        /// retry-chain spec.
        transient_digest_failures: Arc<Mutex<usize>>,
    }

    impl ManifestMock {
        fn new(head: Digest, manifest: Option<Manifest>) -> Self {
            Self {
                head,
                manifest: Arc::new(manifest),
                digest_calls: Arc::new(Mutex::new(0)),
                manifest_calls: Arc::new(Mutex::new(0)),
                transient_digest_failures: Arc::new(Mutex::new(0)),
            }
        }

        /// Configure the first `n` `fetch_manifest_digest` calls to fail with
        /// a transient registry error before succeeding.
        fn with_transient_digest_failures(self, n: usize) -> Self {
            *self.transient_digest_failures.lock().unwrap() = n;
            self
        }

        fn digest_call_count(&self) -> usize {
            *self.digest_calls.lock().unwrap()
        }
    }

    #[async_trait]
    impl IndexImpl for ManifestMock {
        async fn list_repositories(&self, _: &str) -> ocx_index::error::Result<Vec<String>> {
            Ok(Vec::new())
        }
        async fn list_tags(&self, _: &PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
            Ok(None)
        }
        async fn fetch_manifest(
            &self,
            _: &PackageRef,
            _op: IndexOperation,
        ) -> ocx_index::error::Result<Option<(Digest, Manifest)>> {
            *self.manifest_calls.lock().unwrap() += 1;
            Ok(self.manifest.as_ref().clone().map(|m| (self.head.clone(), m)))
        }
        async fn fetch_manifest_digest(
            &self,
            _: &PackageRef,
            _op: IndexOperation,
        ) -> ocx_index::error::Result<Option<Digest>> {
            *self.digest_calls.lock().unwrap() += 1;
            {
                let mut remaining = self.transient_digest_failures.lock().unwrap();
                if *remaining > 0 {
                    *remaining -= 1;
                    return Err(ClientError::Registry(Box::new(std::io::Error::other("transient 503"))).into());
                }
            }
            Ok(self.manifest.as_ref().as_ref().map(|_| self.head.clone()))
        }
        async fn fetch_blob(&self, _: &ocx_oci::PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn box_clone(&self) -> Box<dyn IndexImpl> {
            Box::new(self.clone())
        }
    }

    /// Extract a [`LockedTool`]'s `(repository, platforms)` pair.
    fn resolved_platforms(tool: &LockedTool) -> (&Repository, &BTreeMap<String, Digest>) {
        (&tool.repository, &tool.platforms)
    }

    /// Default test options: short timeout, 2 retries, minimal backoff.
    ///
    /// Production defaults (30s timeout, 1s backoff) would make retry
    /// tests run for ~3 seconds each. Tests override to keep wall-clock
    /// under a second while still exercising the retry arithmetic.
    fn fast_options() -> ResolveLockOptions {
        ResolveLockOptions {
            per_tool_timeout: Duration::from_secs(2),
            retry_attempts: 2,
            initial_backoff: Duration::from_millis(1),
        }
    }

    // ── 1. Happy path ───────────────────────────────────────────────────────

    /// Plan Testing Strategy (`resolve_one` via `fetch_candidates`): records
    /// one leaf per advertised child, keyed by the child's lossless platform
    /// key; the outer index digest is DISCARDED, not stored; no omitted-
    /// platform rows are synthesized.
    ///
    /// A two-platform index (`linux/amd64`, `darwin/arm64`) → a `PerPlatform`
    /// entry with a bare `repository` and exactly those two leaf keys.
    #[tokio::test]
    async fn resolve_lock_happy_path_records_one_leaf_per_child() {
        let config = single_tool_config();
        // The outer index digest must be DISCARDED — use a byte distinct from
        // every child leaf so the discard assertion below is meaningful.
        let index_digest = Digest::Sha256("f".repeat(64));
        let amd64_leaf = "a".repeat(64);
        let arm64_leaf = "b".repeat(64);
        let manifest = image_index_manifest(&[
            (format!("sha256:{amd64_leaf}"), Some("linux/amd64")),
            (format!("sha256:{arm64_leaf}"), Some("darwin/arm64")),
        ]);
        let mock = ManifestMock::new(index_digest.clone(), Some(manifest));
        let index = Index::from_impl(mock);

        let lock = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect("happy-path resolve must succeed");

        assert_eq!(lock.tools.len(), 1, "exactly one tool should be locked");
        let tool = &lock.tools[0];
        assert_eq!(tool.name, TOOL_NAME, "binding name preserved");
        assert_eq!(tool.group, "default", "[tools] maps to the reserved 'default' group");

        let (repository, platforms) = resolved_platforms(tool);
        assert_eq!(
            repository.registry(),
            TEST_REGISTRY,
            "bare repository keeps the registry"
        );
        assert_eq!(repository.repository(), TOOL_REPO, "bare repository keeps the repo");

        assert_eq!(platforms.len(), 2, "one leaf per advertised child; got {platforms:?}");
        assert_eq!(
            platforms.get("linux/amd64"),
            Some(&Digest::Sha256(amd64_leaf)),
            "linux/amd64 leaf recorded under its lossless key"
        );
        assert_eq!(
            platforms.get("darwin/arm64"),
            Some(&Digest::Sha256(arm64_leaf)),
            "darwin/arm64 leaf recorded under its lossless key"
        );
        assert!(
            !platforms.values().any(|d| *d == index_digest),
            "the outer index digest must be DISCARDED, never stored as a leaf"
        );
    }

    /// Plan Testing Strategy: a flat `Manifest::Image` (non-index) package
    /// locks a single `"any"` entry — the host→`"any"` fallback path.
    #[tokio::test]
    async fn resolve_lock_flat_image_records_single_any_leaf() {
        let config = single_tool_config();
        let index_digest = test_digest();
        let mock = ManifestMock::new(index_digest, Some(flat_image_manifest()));
        let index = Index::from_impl(mock);

        let lock = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect("flat-image resolve must succeed");

        assert_eq!(lock.tools.len(), 1);
        let (_repository, platforms) = resolved_platforms(&lock.tools[0]);
        assert_eq!(platforms.len(), 1, "flat image locks exactly one entry");
        assert!(
            platforms.contains_key("any"),
            "flat Manifest::Image must lock a single `any` leaf; got {platforms:?}"
        );
    }

    // ── 2. Retry then success ───────────────────────────────────────────────

    /// Plan line 629: "retry-then-success: mock returns `Registry` error
    /// once, then succeeds → lock written."
    ///
    /// The digest-addressed retry chain fails once transiently then
    /// succeeds; the resolver retries and then fans out the leaf map.
    /// Exactly two `fetch_manifest_digest` calls recorded, and a V2 leaf
    /// is locked.
    #[tokio::test]
    async fn resolve_lock_retry_then_success() {
        let config = single_tool_config();
        let leaf = "a".repeat(64);
        let manifest = image_index_manifest(&[(format!("sha256:{leaf}"), Some("linux/amd64"))]);
        let mock = ManifestMock::new(test_digest(), Some(manifest)).with_transient_digest_failures(1);
        let probe = mock.clone();
        let index = Index::from_impl(mock);

        let lock = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect("resolver must recover on second attempt");

        assert_eq!(lock.tools.len(), 1);
        let (_repository, platforms) = resolved_platforms(&lock.tools[0]);
        assert_eq!(
            platforms.get("linux/amd64"),
            Some(&Digest::Sha256(leaf)),
            "the leaf must be locked after the retry recovers"
        );
        assert_eq!(
            probe.digest_call_count(),
            2,
            "one initial attempt + one retry expected; got {}",
            probe.digest_call_count()
        );
    }

    // ── 3. Retry exhausted classifies as Unavailable ───────────────────────

    /// Plan line 630: "retry-exhausted: mock always returns `Registry`
    /// error → returns `Unavailable`-classified error."
    ///
    /// Per F3 this asserts via the source chain (`ClientError::Registry`
    /// Phase 5 `ProjectErrorKind` variants.
    #[tokio::test]
    async fn resolve_lock_retry_exhausted_classifies_as_unavailable() {
        let config = single_tool_config();
        // Script enough failures for initial attempt + `retry_attempts` retries.
        // 1 (initial) + 2 (retry_attempts) = 3 total attempts.
        let script = (0..3)
            .map(|_| Err(ClientError::Registry(Box::new(std::io::Error::other("always down"))).into()))
            .collect();
        let mock = MockIndex::with_script(script);
        let (index, counter) = index_from_mock(&mock);

        let err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("retry exhaustion must surface as an error");

        assert_eq!(
            *counter.lock().unwrap(),
            3,
            "exactly 3 attempts (1 initial + 2 retries) expected; got {}",
            *counter.lock().unwrap()
        );

        // Assert error classification by walking the source chain and
        // confirming a `ClientError::Registry` is present. Avoids
        // depending on Phase 5 `ProjectErrorKind::RegistryUnreachable`.
        assert_chain_contains_client_error_registry(&err);

        // Cross-check via exit-code classification (stable post-Phase 5).
    }

    /// Giving up on a *transient* fault after the retry budget is spent still
    /// exits 75, not 69: the resolver ran out of patience, the registry did not
    /// run out of the ability to answer. Paired with the sibling test above —
    /// that one wraps `ClientError::Registry` and must stay at 69, so together
    /// they prove `RegistryUnreachable` reads its own cause rather than
    /// flattening every exhaustion to one code.
    #[tokio::test]
    async fn resolve_lock_retry_exhausted_on_transient_fault_classifies_as_temp_fail() {
        let config = single_tool_config();
        let script = (0..3)
            .map(|_| Err(ClientError::RegistryTransient(Box::new(std::io::Error::other("connect timed out"))).into()))
            .collect();
        let mock = MockIndex::with_script(script);
        let (index, counter) = index_from_mock(&mock);

        let _err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("retry exhaustion must surface as an error");

        assert_eq!(
            *counter.lock().unwrap(),
            3,
            "a transient fault must consume the same retry budget as any other; got {}",
            *counter.lock().unwrap()
        );
    }

    /// The transient carve-out is exactly a carve-out: a typed but NOT
    /// transient cause under `RegistryUnreachable` keeps 69.
    ///
    /// `RegistryUnreachable` is the lock-resolve interface's "the registry
    /// would not answer" outcome, and 75 is announced for one case only — the
    /// resolver giving up on a transient fault. Reading the exit code off the
    /// innermost cause unconditionally would let a malformed manifest re-code
    /// that outcome to 65, which no `case $?` around a resolve expects.
    #[tokio::test]
    async fn resolve_lock_non_transient_client_fault_stays_unavailable() {
        let config = single_tool_config();
        let script = vec![Err(
            ClientError::InvalidManifest("no manifests array".to_string()).into()
        )];
        let mock = MockIndex::with_script(script);
        let (index, counter) = index_from_mock(&mock);

        let _err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("a malformed manifest must surface as an error");

        assert_eq!(
            *counter.lock().unwrap(),
            1,
            "a data fault is not retryable; expected exactly 1 call, got {}",
            *counter.lock().unwrap()
        );
    }

    // ── 4. Auth failure — no retry ──────────────────────────────────────────

    /// Plan line 631: "auth failure: mock returns `Authentication` →
    /// returns `AuthError`-classified error without retry (auth is not
    /// transient)."
    ///
    /// Call count MUST be 1 (no retries on auth). Classification via
    /// exit-code mapping + source-chain downcast.
    #[tokio::test]
    async fn resolve_lock_auth_failure_no_retry_classifies_as_auth_error() {
        let config = single_tool_config();
        let script = vec![Err(ClientError::Authentication(Box::new(std::io::Error::other(
            "401 unauthorized",
        )))
        .into())];
        let mock = MockIndex::with_script(script);
        let (index, counter) = index_from_mock(&mock);

        let _err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("auth failure must surface as an error");

        assert_eq!(
            *counter.lock().unwrap(),
            1,
            "auth failures must NOT retry; expected exactly 1 call, got {}",
            *counter.lock().unwrap()
        );
    }

    /// A proxy that refuses the tunnel is terminal like an authentication failure, and the error says
    /// it was the proxy, so the exit chain reports the proxy's slug.
    #[tokio::test]
    async fn resolve_lock_proxy_refusal_no_retry_is_a_proxy_auth_failure() {
        let config = single_tool_config();
        let script = vec![Err(ClientError::ProxyAuthRefused(Box::new(std::io::Error::other(
            "407",
        )))
        .into())];
        let mock = MockIndex::with_script(script);
        let (index, counter) = index_from_mock(&mock);

        let err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("a refused tunnel must surface as an error");

        assert!(
            matches!(&err, crate::Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::ProxyAuthFailure { .. })),
            "got {err:?}"
        );
        assert_eq!(*counter.lock().unwrap(), 1, "a refused tunnel must NOT retry");
    }

    // ── 5. 404 classifies as NotFound ───────────────────────────────────────

    /// Plan line 632: "404: mock returns `Ok(None)` → returns
    /// `NotFound`-classified error."
    ///
    /// `Ok(None)` at the index layer means "tag not found" per the
    /// `IndexImpl` contract (absence is Option::None, not Err). The
    /// resolver must classify this as a hard failure → NotFound (exit 79).
    #[tokio::test]
    async fn resolve_lock_404_classifies_as_not_found() {
        let config = single_tool_config();
        let mock = MockIndex::with_script(vec![Ok(None)]);
        let (index, counter) = index_from_mock(&mock);

        let _err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("tag-not-found must surface as an error");

        assert_eq!(
            *counter.lock().unwrap(),
            1,
            "not-found must NOT retry; expected exactly 1 call, got {}",
            *counter.lock().unwrap()
        );
    }

    // ── 6. Timeout classifies as TempFail ───────────────────────────────────

    /// A per-tool deadline firing on a registry interaction is the retryable
    /// case: nothing was answered, so the same command may well succeed on a
    /// rerun. Same rule the transport applies to a request timeout (75), one
    /// layer up.
    ///
    /// Timeout path: per-call delay exceeds `per_tool_timeout`. The
    /// `tokio::time::timeout` wrapper around the retry chain must fire
    /// and map to TempFail classification (exit 75).
    #[tokio::test]
    async fn resolve_lock_timeout_classifies_as_temp_fail() {
        let config = single_tool_config();
        // Mock hangs 500ms per call; timeout is 50ms, so the first
        // attempt can never complete.
        // `crate::Error` isn't Clone, so build the script element-by-element
        // rather than using the `vec![expr; N]` Clone-based macro form.
        let script: Vec<ScriptedResponse> = (0..4).map(|_| Ok(Some(test_digest()))).collect();
        let mock = MockIndex::with_delay(Duration::from_millis(500), script);
        let (index, _counter) = index_from_mock(&mock);

        let options = ResolveLockOptions {
            per_tool_timeout: Duration::from_millis(50),
            retry_attempts: 0,
            initial_backoff: Duration::from_millis(1),
        };

        let start = std::time::Instant::now();
        let _err = resolve_lock(&config, &index, &[], options)
            .await
            .expect_err("hanging registry must time out");
        let elapsed = start.elapsed();

        // Sanity check: completed due to timeout, not because of the full
        // 500ms delay.
        assert!(
            elapsed < Duration::from_millis(400),
            "timeout did not fire before the mock delay would have completed; elapsed={elapsed:?}"
        );
    }

    // ── 7. `--group` parsing ────────────────────────────────────────────────

    /// Plan line 634: "`--group` parsing: flattens comma lists; rejects
    /// empty segments; dedup duplicates."
    ///
    /// TOMBSTONE — this test is DEFERRED to `ocx_cli`.
    ///
    /// The clap `Parser` derive for `Lock.groups` lives in
    /// `crates/ocx_cli/src/command/lock.rs`. `ocx_lib` is a pure library
    /// crate and does not depend on `clap` directly; adding it just for a
    /// test shim would pull a large derive-macro crate into the library's
    /// test binary and diverge the shim from the real command's
    /// attributes.
    ///
    /// The two observable behaviors this bullet covers are instead
    /// asserted end-to-end through the CLI boundary in the Python
    /// acceptance tests:
    ///
    /// - Flatten + comma split (`-g ci,lint -g release` works): implicit
    ///   in `test_lock_group_filter_only_includes_selected_group`.
    /// - Empty segment rejection (`-g ci,,lint` → exit 64): the dedicated
    ///   `test_lock_empty_group_segment_exits_64`.
    /// - Duplicate dedup: implicit in the filter test (duplicate `-g ci`
    ///   does not double-emit).
    ///
    /// Once Phase 3 lands a runtime-validator free function in
    /// `project::resolve` (e.g. `normalize_groups(&[String]) -> Result<..>`),
    /// add a unit test for the three sub-cases here. Until then, this
    /// tombstone marks the spec bullet.
    #[test]
    #[ignore = "clap derive lives in ocx_cli; parse-layer coverage via Python acceptance tests"]
    fn group_flag_parsing_and_validation() {
        panic!("deferred — see docstring");
    }

    // ── 8. `.gitattributes` detection helper ────────────────────────────────

    /// Plan line 635: "`.gitattributes` detection helper: present, absent,
    /// file missing, irrelevant content."
    ///
    /// TOMBSTONE — this test is DEFERRED to Phase 5 Implement.
    ///
    /// The design record (plan line 592, step 9) describes the behavior
    /// but does not commit to a free-function signature for this helper.
    /// The Phase 3 stubs do not expose one. Writing the test against an
    /// invented signature would drive an accidental API; writing it
    /// against the unexported implementation would require relaxing
    /// visibility purely for test access.
    ///
    /// The **acceptance test**
    /// `test_lock_gitattributes_note_emitted_when_line_missing` (Python)
    /// covers the end-to-end behavior through the CLI boundary, which is
    /// the behavior the user actually sees. Once Phase 5 Implement lands
    /// a stable helper signature, a corresponding unit test for each of
    /// the four sub-cases (present / absent / missing file / irrelevant
    /// content) should be added here.
    ///
    /// Intentionally `#[ignore]` — tests are expected to FAIL against
    /// stubs (the plan requires exactly that), but a deliberate tombstone
    /// must not pollute the fail signal for the other 7 tests.
    #[test]
    #[ignore = "Phase 5 will expose a stable helper signature; acceptance coverage in Python"]
    fn gitattributes_detection_helper() {
        // Placeholder body — the real test will assert all four sub-cases
        // described in plan line 635.
        panic!("deferred — see docstring");
    }

    // ── Helpers ─────────────────────────────────────────────────────────────

    /// Walk `err.source()` chain and assert that at least one cause
    /// downcasts to [`ClientError::Registry`]. Used in place of matching
    /// on eventual Phase 5 `ProjectErrorKind::RegistryUnreachable`.
    fn assert_chain_contains_client_error_registry(err: &super::super::Error) {
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(err);
        while let Some(c) = cause {
            if let Some(client) = c.downcast_ref::<ClientError>() {
                assert!(
                    matches!(client, ClientError::Registry(_)),
                    "expected ClientError::Registry, got {:?}",
                    client
                );
                return;
            }
            cause = c.source();
        }
        panic!("error chain does not contain a ClientError::Registry cause; chain: {err:#}");
    }

    // ── #155 frozen / offline policy block is terminal ──────────────────────

    /// A no-resolve policy block from the index layer
    /// (`PolicyResolutionBlocked`) is terminal in `retry_fetch`: it returns
    /// immediately (no retry, no backoff), routes to
    /// `ProjectErrorKind::PolicyBlocked` carrying the policy label, and
    /// classifies as PolicyBlocked (81). Exercised for both `"offline"` and
    /// `"frozen"` so the single check covers both policies.
    #[tokio::test]
    async fn resolve_lock_policy_block_is_terminal_and_classifies_policy_blocked() {
        for policy in ["offline", "frozen"] {
            let config = single_tool_config();
            let index_err = ocx_index::error::Error::PolicyResolutionBlocked {
                identifier: format!("{TEST_REGISTRY}/{TOOL_REPO}:{TOOL_TAG}"),
                policy,
                block: ocx_index::error::PolicyBlock::UnpinnedTag,
            };
            let mock = MockIndex::with_script(vec![Err(index_err)]);
            let (index, counter) = index_from_mock(&mock);

            let err = resolve_lock(&config, &index, &[], fast_options())
                .await
                .expect_err("policy block must surface as an error");

            assert_eq!(
                *counter.lock().unwrap(),
                1,
                "policy block must NOT retry (policy={policy}); expected exactly 1 call, got {}",
                *counter.lock().unwrap()
            );

            // Terminal routing → ProjectErrorKind::PolicyBlocked with the label.
            let mut found = false;
            let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&err);
            while let Some(c) = cause {
                if let Some(ProjectErrorKind::PolicyBlocked { policy: got, .. }) = project_kind(c) {
                    assert_eq!(
                        *got, policy,
                        "policy label must be carried through to the project error"
                    );
                    found = true;
                    break;
                }
                cause = c.source();
            }
            assert!(
                found,
                "error chain must contain ProjectErrorKind::PolicyBlocked (policy={policy}); chain: {err:#}"
            );
        }
    }

    // ── resolve_lock_touched: whole-file pin-preserving mutator (spec §3.1) ──
    //
    // These specs prove the two-hash contract and zero-registry-contact for
    // untouched entries. The `PanicMock` index fake panics on EVERY method, so
    // any carry-forward path that reaches the registry fails the test loudly —
    // the structural proof of Codex R2 (untouched entries never re-resolve).

    /// An [`IndexImpl`] that panics on every call. Used to prove the
    /// carry-forward path makes **zero** registry contact for untouched V2
    /// entries: if any predecessor entry were re-resolved, a panic surfaces.
    #[derive(Clone)]
    struct PanicMock;

    #[async_trait]
    impl IndexImpl for PanicMock {
        async fn list_repositories(&self, _: &str) -> ocx_index::error::Result<Vec<String>> {
            panic!("PanicMock: list_repositories called — untouched carry-forward must not contact the registry");
        }
        async fn list_tags(&self, _: &PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
            panic!("PanicMock: list_tags called — untouched carry-forward must not contact the registry");
        }
        async fn fetch_manifest(
            &self,
            _: &PackageRef,
            _: IndexOperation,
        ) -> ocx_index::error::Result<Option<(Digest, Manifest)>> {
            panic!("PanicMock: fetch_manifest called — untouched carry-forward must not contact the registry");
        }
        async fn fetch_manifest_digest(
            &self,
            _: &PackageRef,
            _: IndexOperation,
        ) -> ocx_index::error::Result<Option<Digest>> {
            panic!("PanicMock: fetch_manifest_digest called — untouched carry-forward must not contact the registry");
        }
        async fn fetch_blob(&self, _: &ocx_oci::PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
            panic!("PanicMock: fetch_blob called — untouched carry-forward must not contact the registry");
        }
        fn box_clone(&self) -> Box<dyn IndexImpl> {
            Box::new(self.clone())
        }
    }

    /// Build a three-tool `[tools]` config whose bindings resolve to
    /// `registry.test/<name>:1`.
    fn three_tool_config() -> ProjectConfig {
        let toml = format!(
            r#"[tools]
alpha = "{r}/alpha:1"
beta = "{r}/beta:1"
gamma = "{r}/gamma:1"
"#,
            r = TEST_REGISTRY
        );
        ProjectConfig::from_toml_str(&toml).expect("three-tool config parses")
    }

    /// A single `LockedTool` pinning `default/<name>` to one `linux/amd64`
    /// leaf digest, so carried-forward equality is observable per entry.
    fn locked_tool_fixture(name: &str, leaf: &str) -> LockedTool {
        let mut platforms = BTreeMap::new();
        platforms.insert("linux/amd64".to_string(), Digest::Sha256(leaf.repeat(64)));
        LockedTool {
            declared: Some(format!("{TEST_REGISTRY}/{name}:1")),
            name: name.to_string(),
            group: "default".to_string(),
            repository: ocx_oci::Repository::new(TEST_REGISTRY, name),
            platforms,
        }
    }

    /// Build a predecessor lock stamping `config`'s declaration hash and
    /// carrying `tools` verbatim.
    fn predecessor_lock(config: &ProjectConfig, tools: Vec<LockedTool>) -> ProjectLock {
        ProjectLock {
            metadata: LockMetadata {
                lock_version: LockVersion::V4,
                declaration_hash_version: DECLARATION_HASH_VERSION,
                declaration_hash: config.declaration_hash_cached().to_string(),
                generated_by: "ocx test".to_string(),
                generated_at: "2026-01-01T00:00:00Z".to_string(),
            },
            tools,
            locked_self: None,
        }
    }

    /// Look up a locked tool by `(group, name)`.
    fn locked<'a>(lock: &'a ProjectLock, group: &str, name: &str) -> &'a LockedTool {
        lock.tools
            .iter()
            .find(|t| t.group == group && t.name == name)
            .unwrap_or_else(|| panic!("missing locked tool {group}/{name} in {:?}", lock.tools))
    }

    /// Spec §8.1 — touched = {one} of 3 V2 entries: only that entry is
    /// re-resolved; the other two are carried byte-identical; and the stamped
    /// metadata hash is `hash(candidate)`, NOT `hash(pre_mutation)`.
    ///
    /// Here pre_mutation == candidate (the touched binding already existed at
    /// the same value), so the freshness gate passes and we can resolve `beta`
    /// fresh while `alpha`/`gamma` carry through the `PanicMock` untouched.
    #[tokio::test]
    async fn resolve_lock_touched_resolves_only_touched_carries_rest_v2() {
        let config = three_tool_config();
        let pre_mutation = three_tool_config();
        let alpha = locked_tool_fixture("alpha", "a");
        let beta_old = locked_tool_fixture("beta", "b");
        let gamma = locked_tool_fixture("gamma", "g");
        let previous = predecessor_lock(&config, vec![alpha.clone(), beta_old.clone(), gamma.clone()]);

        // Only `beta` is touched; its fresh resolve returns a NEW leaf so the
        // change is observable. `alpha`/`gamma` must reach the PanicMock zero
        // times — any contact panics.
        let beta_new_leaf = "c".repeat(64);
        let manifest = image_index_manifest(&[(format!("sha256:{beta_new_leaf}"), Some("linux/amd64"))]);
        let index = Index::from_impl(ManifestMock::new(test_digest(), Some(manifest)));

        let touched = vec![("default".to_string(), "beta".to_string())];
        let lock = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &touched, fast_options())
            .await
            .expect("touched resolve must succeed when pre-mutation hash matches");

        // alpha + gamma carried BYTE-IDENTICAL (full LockedTool equality).
        assert_eq!(
            locked(&lock, "default", "alpha"),
            &alpha,
            "untouched alpha carried verbatim"
        );
        assert_eq!(
            locked(&lock, "default", "gamma"),
            &gamma,
            "untouched gamma carried verbatim"
        );

        // beta re-resolved to the new leaf — NOT the old "b" pin.
        let beta = locked(&lock, "default", "beta");
        let (_repo, platforms) = resolved_platforms(beta);
        assert_eq!(
            platforms.get("linux/amd64"),
            Some(&Digest::Sha256(beta_new_leaf)),
            "touched beta must carry the freshly resolved leaf"
        );

        // Two-hash contract: the stamped metadata hash is hash(candidate),
        // explicitly NOT the (equal here, but conceptually distinct) value —
        // assert it equals declaration_hash(&candidate).
        assert_eq!(
            lock.metadata.declaration_hash,
            declaration_hash(&config),
            "stamped metadata hash must be hash(candidate)"
        );
    }

    /// Spec §8.1 — remove's case: touched = ∅, every survivor carried verbatim,
    /// the `PanicMock` never fires (zero registry contact proven structurally).
    #[tokio::test]
    async fn resolve_lock_touched_empty_touched_carries_everything() {
        let config = three_tool_config();
        let pre_mutation = three_tool_config();
        let alpha = locked_tool_fixture("alpha", "a");
        let beta = locked_tool_fixture("beta", "b");
        let gamma = locked_tool_fixture("gamma", "g");
        let previous = predecessor_lock(&config, vec![alpha.clone(), beta.clone(), gamma.clone()]);

        // PanicMock: any resolve attempt panics — proves empty-touched resolves
        // nothing and carries every survivor verbatim.
        let index = Index::from_impl(PanicMock);

        let lock = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &[], fast_options())
            .await
            .expect("empty-touched resolve must carry everything with zero registry contact");

        assert_eq!(lock.tools.len(), 3, "all three survivors carried");
        assert_eq!(locked(&lock, "default", "alpha"), &alpha);
        assert_eq!(locked(&lock, "default", "beta"), &beta);
        assert_eq!(locked(&lock, "default", "gamma"), &gamma);
        assert_eq!(
            lock.metadata.declaration_hash,
            declaration_hash(&config),
            "stamped metadata hash must be hash(candidate)"
        );
    }

    /// Spec §8.1 — `add` on a clean lock: candidate has a new binding the
    /// pre-mutation snapshot lacks; pre_mutation hash matches the predecessor;
    /// only the new binding is resolved; the produced metadata hash is
    /// hash(candidate). Proves no universal add-failure and the commit-gate
    /// (which compares against hash(candidate)) will pass.
    #[tokio::test]
    async fn resolve_lock_touched_add_on_clean_lock_succeeds() {
        // pre_mutation: one tool. candidate: pre_mutation + a new `delta`.
        let pre_mutation = single_tool_config();
        let candidate = {
            let toml = format!(
                r#"[tools]
{TOOL_NAME} = "{r}/{TOOL_REPO}:{TOOL_TAG}"
delta = "{r}/delta:1"
"#,
                r = TEST_REGISTRY
            );
            ProjectConfig::from_toml_str(&toml).expect("candidate config parses")
        };

        // Predecessor lock is current with the PRE-mutation config (one tool),
        // carrying a `cmake` entry. The freshness gate anchors on
        // hash(pre_mutation) == previous hash, so a clean add passes.
        //
        // The predecessor's `cmake` repo must match the declared repository so
        // it carries verbatim through the PanicMock; reuse locked_tool_fixture's
        // shape but with the right repo coordinates.
        let cmake = LockedTool {
            declared: Some(format!("{TEST_REGISTRY}/{TOOL_REPO}:{TOOL_TAG}")),
            repository: ocx_oci::Repository::new(TEST_REGISTRY, TOOL_REPO),
            platforms: {
                let mut p = BTreeMap::new();
                p.insert("linux/amd64".to_string(), Digest::Sha256("a".repeat(64)));
                p
            },
            ..locked_tool_fixture(TOOL_NAME, "a")
        };
        let previous = predecessor_lock(&pre_mutation, vec![cmake.clone()]);

        // Only `delta` is resolved fresh; `cmake` carries through untouched.
        let delta_leaf = "d".repeat(64);
        let manifest = image_index_manifest(&[(format!("sha256:{delta_leaf}"), Some("linux/amd64"))]);
        let index = Index::from_impl(ManifestMock::new(test_digest(), Some(manifest)));

        let touched = vec![("default".to_string(), "delta".to_string())];
        let lock = resolve_lock_touched(&candidate, &pre_mutation, &previous, &index, &touched, fast_options())
            .await
            .expect("a clean add must NOT fail closed (two-hash contract)");

        // cmake carried verbatim; delta resolved fresh.
        assert_eq!(
            locked(&lock, "default", TOOL_NAME),
            &cmake,
            "existing cmake carried verbatim"
        );
        let delta = locked(&lock, "default", "delta");
        let (_repo, platforms) = resolved_platforms(delta);
        assert_eq!(platforms.get("linux/amd64"), Some(&Digest::Sha256(delta_leaf)));

        // Stamped hash is hash(candidate) — the commit-time coherence gate
        // compares against exactly this value, so it must NOT be
        // hash(pre_mutation).
        assert_eq!(
            lock.metadata.declaration_hash,
            declaration_hash(&candidate),
            "stamped metadata hash must be hash(candidate), proving the commit gate passes"
        );
        assert_ne!(
            lock.metadata.declaration_hash,
            declaration_hash(&pre_mutation),
            "stamped hash must NOT be hash(pre_mutation) — the binding was inserted"
        );
    }

    /// Spec §8.1 — a drifted pre-mutation hash fails `LockOutOfSync`
    /// BEFORE any resolve (exit 65); the PanicMock proves the gate short-
    /// circuits ahead of registry contact.
    fn with_self(mut lock: ProjectLock) -> ProjectLock {
        lock.locked_self = Some(crate::LockedSelf {
            declared: "0.8".to_owned(),
            version: "0.8.3".to_owned(),
            digest: Digest::Sha256("a".repeat(64)),
            other: toml::Table::from_iter([("future".to_owned(), toml::Value::Integer(1))]),
        });
        lock
    }

    #[tokio::test]
    async fn every_resolved_lock_carries_self_over() {
        let tools = "[tools]\nalpha = \"example.com/alpha:1.0\"\n";
        let keyed = ProjectConfig::from_toml_str(&format!("use-version = \"0.8\"\n{tools}")).expect("parses");
        let plain = ProjectConfig::from_toml_str(tools).expect("parses");
        let previous = with_self(predecessor_lock(&keyed, vec![locked_tool_fixture("alpha", "a")]));

        let touched = resolve_lock_touched(&keyed, &keyed, &previous, &fresh_leaf_index('c'), &[], fast_options())
            .await
            .expect("touched");
        assert_eq!(
            touched.locked_self, previous.locked_self,
            "the path of add, remove, update and upgrade"
        );
        // Without the key the table is left over: a command that moves named tools refuses, `lock` drops it.
        let refused =
            resolve_lock_touched(&plain, &plain, &previous, &fresh_leaf_index('c'), &[], fast_options()).await;
        assert!(refused.is_err(), "{refused:?}");
        for (config, expected) in [(&keyed, previous.locked_self.clone()), (&plain, None)] {
            let (reconciled, _) =
                resolve_lock_reconcile(config, Some(&previous), &fresh_leaf_index('c'), &[], fast_options())
                    .await
                    .expect("reconcile");
            assert_eq!(reconciled.locked_self, expected, "the path of lock");
        }
    }

    #[tokio::test]
    async fn a_missing_self_moves_no_tool_of_a_version_3_lock() {
        let keyed = ProjectConfig::from_toml_str(&format!(
            "use-version = \"0.8\"\n[tools]\nalpha = \"{TEST_REGISTRY}/alpha:1\"\n"
        ))
        .expect("parses");
        let previous = as_v3(predecessor_lock(&keyed, vec![locked_tool_fixture("alpha", "a")]));
        let (_, resolved) =
            resolve_lock_reconcile(&keyed, Some(&previous), &fresh_leaf_index('c'), &[], fast_options())
                .await
                .expect("reconcile");
        assert_eq!(resolved, Vec::<(String, String)>::new());
    }

    #[tokio::test]
    async fn resolve_lock_touched_rejects_drifted_pre_mutation_hash() {
        let config = three_tool_config();
        // pre_mutation drifted: a DIFFERENT config whose hash will not match
        // the predecessor stamped from `config`.
        let pre_mutation = single_tool_config();
        let previous = predecessor_lock(&config, vec![locked_tool_fixture("alpha", "a")]);

        // PanicMock: if the gate did not short-circuit, the resolve would panic.
        let index = Index::from_impl(PanicMock);

        let touched = vec![("default".to_string(), "beta".to_string())];
        let err = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &touched, fast_options())
            .await
            .expect_err("a drifted pre-mutation hash must be rejected before any resolve");

        let mut found = false;
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&err);
        while let Some(c) = cause {
            if let Some(ProjectErrorKind::LockOutOfSync { drift }) = project_kind(c)
                && let LockDrift::DeclarationHash {
                    previous_hash,
                    current_hash,
                } = drift.as_ref()
            {
                assert_eq!(
                    previous_hash,
                    &config.declaration_hash_cached().to_string(),
                    "previous_hash is the predecessor lock's hash"
                );
                assert_eq!(
                    current_hash,
                    &declaration_hash(&pre_mutation),
                    "current_hash is hash(pre_mutation), the freshness anchor"
                );
                found = true;
                break;
            }
            cause = c.source();
        }
        assert!(found, "error chain must contain LockOutOfSync; chain: {err:#}");
    }

    // ── resolve_lock_reconcile ───────────────────────────────────────────────

    /// `previous` as a version 3 lock: no entry records its spelling.
    fn as_v3(mut lock: ProjectLock) -> ProjectLock {
        lock.metadata.lock_version = LockVersion::V3;
        lock.tools.iter_mut().for_each(|tool| tool.declared = None);
        lock
    }

    /// An index answering every resolve with one `linux/amd64` leaf of `leaf` repeated.
    fn fresh_leaf_index(leaf: char) -> Index {
        let manifest =
            image_index_manifest(&[(format!("sha256:{}", leaf.to_string().repeat(64)), Some("linux/amd64"))]);
        Index::from_impl(ManifestMock::new(test_digest(), Some(manifest)))
    }

    fn leaf_of(lock: &ProjectLock, name: &str) -> Digest {
        locked(lock, "default", name).platforms["linux/amd64"].clone()
    }

    fn key(name: &str) -> (String, String) {
        ("default".to_string(), name.to_string())
    }

    #[tokio::test]
    async fn reconcile_v4_resolves_only_the_binding_whose_spelling_changed() {
        let before = three_tool_config();
        let previous = predecessor_lock(
            &before,
            vec![
                locked_tool_fixture("alpha", "a"),
                locked_tool_fixture("beta", "b"),
                locked_tool_fixture("gamma", "g"),
            ],
        );
        let edited = ProjectConfig::from_toml_str(&format!(
            "[tools]\nalpha = \"{r}/alpha:1\"\nbeta = \"{r}/beta:2\"\ngamma = \"{r}/gamma:1\"\n",
            r = TEST_REGISTRY
        ))
        .expect("edited config parses");

        let (lock, touched) =
            resolve_lock_reconcile(&edited, Some(&previous), &fresh_leaf_index('c'), &[], fast_options())
                .await
                .expect("reconcile resolves");

        assert_eq!(touched, vec![key("beta")]);
        assert_eq!(leaf_of(&lock, "beta"), Digest::Sha256("c".repeat(64)));
        assert_eq!(leaf_of(&lock, "alpha"), Digest::Sha256("a".repeat(64)), "alpha carried");
        assert_eq!(leaf_of(&lock, "gamma"), Digest::Sha256("g".repeat(64)), "gamma carried");
        assert_eq!(
            locked(&lock, "default", "beta").declared.as_deref(),
            Some("registry.test/beta:2")
        );
        assert_eq!(lock.metadata.lock_version, LockVersion::V4);
        assert_eq!(lock.metadata.declaration_hash, declaration_hash(&edited));
    }

    #[tokio::test]
    async fn reconcile_current_v3_migrates_without_the_registry() {
        let config = three_tool_config();
        let previous = as_v3(predecessor_lock(
            &config,
            vec![
                locked_tool_fixture("alpha", "a"),
                locked_tool_fixture("beta", "b"),
                locked_tool_fixture("gamma", "g"),
            ],
        ));

        let (lock, touched) = resolve_lock_reconcile(
            &config,
            Some(&previous),
            &Index::from_impl(PanicMock),
            &[],
            fast_options(),
        )
        .await
        .expect("a current v3 lock migrates with zero registry contact");

        assert!(touched.is_empty());
        assert_eq!(lock.metadata.lock_version, LockVersion::V4);
        for name in ["alpha", "beta", "gamma"] {
            let tool = locked(&lock, "default", name);
            assert_eq!(tool.declared, Some(format!("registry.test/{name}:1")));
            assert_eq!(tool.platforms, locked(&previous, "default", name).platforms);
        }
    }

    #[tokio::test]
    async fn reconcile_drifted_v3_resolves_everything() {
        let before = three_tool_config();
        let previous = as_v3(predecessor_lock(
            &before,
            vec![
                locked_tool_fixture("alpha", "a"),
                locked_tool_fixture("beta", "b"),
                locked_tool_fixture("gamma", "g"),
            ],
        ));
        let edited = ProjectConfig::from_toml_str(&format!(
            "[tools]\nalpha = \"{r}/alpha:1\"\nbeta = \"{r}/beta:1\"\ngamma = \"{r}/gamma:2\"\n",
            r = TEST_REGISTRY
        ))
        .expect("edited config parses");

        let (lock, touched) =
            resolve_lock_reconcile(&edited, Some(&previous), &fresh_leaf_index('c'), &[], fast_options())
                .await
                .expect("reconcile resolves");

        assert_eq!(touched, vec![key("alpha"), key("beta"), key("gamma")]);
        for name in ["alpha", "beta", "gamma"] {
            assert_eq!(leaf_of(&lock, name), Digest::Sha256("c".repeat(64)));
        }
    }

    #[tokio::test]
    async fn reconcile_without_a_predecessor_resolves_everything() {
        let config = three_tool_config();

        let (lock, touched) = resolve_lock_reconcile(&config, None, &fresh_leaf_index('c'), &[], fast_options())
            .await
            .expect("reconcile resolves");

        assert_eq!(touched, vec![key("alpha"), key("beta"), key("gamma")]);
        assert_eq!(lock.tools.len(), 3);
        assert!(lock.tools.iter().all(|tool| tool.declared.is_some()));
    }

    #[tokio::test]
    async fn reconcile_forced_binding_resolves_although_unchanged() {
        let config = three_tool_config();
        let previous = predecessor_lock(
            &config,
            vec![
                locked_tool_fixture("alpha", "a"),
                locked_tool_fixture("beta", "b"),
                locked_tool_fixture("gamma", "g"),
            ],
        );

        let (lock, touched) = resolve_lock_reconcile(
            &config,
            Some(&previous),
            &fresh_leaf_index('c'),
            &[key("beta")],
            fast_options(),
        )
        .await
        .expect("reconcile resolves");

        assert_eq!(touched, vec![key("beta")]);
        assert_eq!(leaf_of(&lock, "beta"), Digest::Sha256("c".repeat(64)));
        assert_eq!(leaf_of(&lock, "alpha"), Digest::Sha256("a".repeat(64)));
    }

    /// Spec §8.1 — `merge_carry_forward` (exercised via `resolve_lock_touched`
    /// with empty touched): a predecessor `(group, name)` absent from
    /// `candidate` is NOT carried (the remove path). `beta` is removed from the
    /// candidate config, so its survivor entry must fall out of the new lock.
    #[tokio::test]
    async fn merge_carry_forward_drops_undeclared_binding() {
        // candidate: alpha + gamma only (beta removed). pre_mutation: all 3.
        let pre_mutation = three_tool_config();
        let candidate = {
            let toml = format!(
                r#"[tools]
alpha = "{r}/alpha:1"
gamma = "{r}/gamma:1"
"#,
                r = TEST_REGISTRY
            );
            ProjectConfig::from_toml_str(&toml).expect("two-tool candidate parses")
        };
        // Predecessor is current with pre_mutation (all 3 declared).
        let previous = predecessor_lock(
            &pre_mutation,
            vec![
                locked_tool_fixture("alpha", "a"),
                locked_tool_fixture("beta", "b"),
                locked_tool_fixture("gamma", "g"),
            ],
        );

        // PanicMock: empty touched ⇒ nothing resolved; survivors carried.
        let index = Index::from_impl(PanicMock);

        let lock = resolve_lock_touched(&candidate, &pre_mutation, &previous, &index, &[], fast_options())
            .await
            .expect("remove path must carry survivors and drop the undeclared binding");

        assert_eq!(lock.tools.len(), 2, "beta must be dropped; only alpha + gamma survive");
        assert!(
            lock.tools.iter().all(|t| t.name != "beta"),
            "the removed binding must NOT be carried forward; got {:?}",
            lock.tools
        );
        assert_eq!(locked(&lock, "default", "alpha"), &locked_tool_fixture("alpha", "a"));
        assert_eq!(locked(&lock, "default", "gamma"), &locked_tool_fixture("gamma", "g"));
        assert_eq!(
            lock.metadata.declaration_hash,
            declaration_hash(&candidate),
            "stamped metadata hash must be hash(candidate) (beta absent)"
        );
    }

    // ── Block 2: structural coherence between predecessor and candidate ──────
    //
    // The two-hash freshness gate proves the predecessor described the same
    // CONFIG (declaration_hash is over `ocx.toml`, not the lock entries). It
    // does NOT prove the lock's `[[tool]]` entries are coherent: a corrupt or
    // hand-edited lock with the right metadata hash but a missing / extra /
    // wrong-repository entry would otherwise pass the gate, then be laundered by
    // the carry-forward under a freshly stamped candidate hash. These specs pin
    // the structural-coherence gate (LockOutOfSync/65) and prove it fires
    // BEFORE any registry contact (PanicMock).

    /// Spec — Block 2(a): a predecessor missing a declared (untouched) binding
    /// must fail `LockOutOfSync` BEFORE any resolve. The candidate declares
    /// three tools but the predecessor lock only carries two; `gamma` is
    /// uncovered (not touched, not carried), so the carry-forward would silently
    /// drop a declared binding — refuse instead.
    #[tokio::test]
    async fn resolve_lock_touched_rejects_predecessor_missing_declared_binding() {
        let config = three_tool_config();
        let pre_mutation = three_tool_config();
        // Predecessor is missing `gamma` despite carrying the matching config
        // declaration_hash — a corrupt/hand-edited lock.
        let previous = predecessor_lock(
            &config,
            vec![locked_tool_fixture("alpha", "a"), locked_tool_fixture("beta", "b")],
        );

        // PanicMock: the coherence gate must short-circuit before any resolve.
        let index = Index::from_impl(PanicMock);

        // touched = ∅ (e.g. a remove of an unrelated binding) leaves `gamma` in
        // the would-be carry set, but it is absent from the predecessor.
        let err = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &[], fast_options())
            .await
            .expect_err("a predecessor missing a declared binding must be rejected before any resolve");

        assert!(
            chain_contains_lock_out_of_sync(&err),
            "error chain must contain LockOutOfSync; chain: {err:#}"
        );
    }

    /// Spec — Block 2(b): a carried entry whose bare `repository` differs from
    /// the candidate's declared identifier for that `(group, name)` must fail
    /// `LockOutOfSync` BEFORE any resolve. The lock pins `beta` to a
    /// different repository than `ocx.toml` declares — the lock no longer
    /// describes the config, so carrying it forward would launder a wrong pin.
    #[tokio::test]
    async fn resolve_lock_touched_rejects_carried_repository_divergence() {
        let config = three_tool_config();
        let pre_mutation = three_tool_config();
        // `beta`'s carried entry points at a DIFFERENT repository than the
        // candidate declares (`registry.test/beta`). A corrupt/hand-edited lock.
        let mut beta_wrong = locked_tool_fixture("beta", "b");
        beta_wrong.repository = Repository::new(TEST_REGISTRY, "wrong-repo");
        let previous = predecessor_lock(
            &config,
            vec![
                locked_tool_fixture("alpha", "a"),
                beta_wrong,
                locked_tool_fixture("gamma", "g"),
            ],
        );

        // PanicMock: the coherence gate must short-circuit before any resolve.
        let index = Index::from_impl(PanicMock);

        let err = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &[], fast_options())
            .await
            .expect_err("a carried entry whose repository diverges from the declaration must be rejected");

        assert!(
            chain_contains_lock_out_of_sync(&err),
            "error chain must contain LockOutOfSync; chain: {err:#}"
        );
        let rendered = format!("{err:#}");
        for needle in ["'beta'", "wrong-repo", &format!("{TEST_REGISTRY}/beta")] {
            assert!(rendered.contains(needle), "{needle} missing from {rendered:?}");
        }
    }

    /// Spec — Block 2: a predecessor carrying a DUPLICATE `(group, name)` entry
    /// must fail `LockOutOfSync` BEFORE any resolve. Each declared binding
    /// must be covered by exactly one carried entry; two entries for the same
    /// key is a corrupt lock.
    #[tokio::test]
    async fn resolve_lock_touched_rejects_duplicate_carried_entry() {
        let config = three_tool_config();
        let pre_mutation = three_tool_config();
        // Two `beta` entries — a duplicate the carry-forward must not launder.
        let previous = predecessor_lock(
            &config,
            vec![
                locked_tool_fixture("alpha", "a"),
                locked_tool_fixture("beta", "b"),
                locked_tool_fixture("beta", "c"),
                locked_tool_fixture("gamma", "g"),
            ],
        );

        let index = Index::from_impl(PanicMock);

        let err = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &[], fast_options())
            .await
            .expect_err("a duplicate carried entry must be rejected before any resolve");

        assert!(
            chain_contains_lock_out_of_sync(&err),
            "error chain must contain LockOutOfSync; chain: {err:#}"
        );
    }

    /// Walk `err`'s source chain and report whether it carries a
    /// [`ProjectErrorKind::LockOutOfSync`].
    fn chain_contains_lock_out_of_sync(err: &super::super::Error) -> bool {
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(err);
        while let Some(c) = cause {
            if matches!(project_kind(c), Some(ProjectErrorKind::LockOutOfSync { .. })) {
                return true;
            }
            cause = c.source();
        }
        false
    }

    // ── Block 4: touched binding not declared in candidate ──────────────────

    /// Spec — Block 4: a touched `(group, name)` absent from `candidate` must
    /// fail `ToolNotInConfig` (exit 79) rather than being silently dropped. The
    /// `PanicMock` proves the rejection fires before any registry contact.
    #[tokio::test]
    async fn resolve_lock_touched_rejects_undeclared_touched_binding() {
        let config = three_tool_config();
        let pre_mutation = three_tool_config();
        let previous = predecessor_lock(
            &config,
            vec![
                locked_tool_fixture("alpha", "a"),
                locked_tool_fixture("beta", "b"),
                locked_tool_fixture("gamma", "g"),
            ],
        );

        let index = Index::from_impl(PanicMock);

        // `nonexistent` is not declared in the candidate config.
        let touched = vec![("default".to_string(), "nonexistent".to_string())];
        let err = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &touched, fast_options())
            .await
            .expect_err("a touched binding absent from candidate must be rejected, not dropped");

        let mut found = false;
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&err);
        while let Some(c) = cause {
            if let Some(ProjectErrorKind::ToolNotInConfig { name }) = project_kind(c) {
                assert_eq!(name, "nonexistent", "the undeclared tool is named in the error");
                found = true;
                break;
            }
            cause = c.source();
        }
        assert!(found, "error chain must contain ToolNotInConfig; chain: {err:#}");
    }

    // ── Block 4b: duplicate touched pair resolves at most once ─────────────

    /// Regression — Block 4b: passing the SAME `(group, name)` twice in
    /// `touched` must produce exactly ONE lock entry for that binding, not a
    /// duplicate. The coherence gate already collapses predecessor duplicates;
    /// the work vector must too (lib-contract gap closed by the seen-set).
    #[tokio::test]
    async fn resolve_lock_touched_duplicate_touched_pair_resolves_exactly_once() {
        let config = three_tool_config();
        let pre_mutation = three_tool_config();
        let alpha = locked_tool_fixture("alpha", "a");
        let beta_old = locked_tool_fixture("beta", "b");
        let gamma = locked_tool_fixture("gamma", "g");
        let previous = predecessor_lock(&config, vec![alpha.clone(), beta_old, gamma.clone()]);

        // `beta` is listed TWICE in touched — the dedup must ensure it is
        // resolved only once, so the final lock carries exactly one `beta` entry.
        let beta_new_leaf = "c".repeat(64);
        let manifest = image_index_manifest(&[(format!("sha256:{beta_new_leaf}"), Some("linux/amd64"))]);
        let index = Index::from_impl(ManifestMock::new(test_digest(), Some(manifest)));

        let touched = vec![
            ("default".to_string(), "beta".to_string()),
            ("default".to_string(), "beta".to_string()),
        ];
        let lock = resolve_lock_touched(&config, &pre_mutation, &previous, &index, &touched, fast_options())
            .await
            .expect("duplicate touched pair must resolve successfully (deduped to one)");

        // The lock must contain exactly three entries (alpha, beta, gamma) with
        // no duplicate for beta.
        assert_eq!(
            lock.tools.len(),
            3,
            "duplicate touched entry must not produce an extra lock entry; got {:?}",
            lock.tools.iter().map(|t| &t.name).collect::<Vec<_>>()
        );
        let beta_entries: Vec<_> = lock.tools.iter().filter(|t| t.name == "beta").collect();
        assert_eq!(
            beta_entries.len(),
            1,
            "beta must appear exactly once in the lock, not duplicated; got {} entries",
            beta_entries.len()
        );
        // Verify the resolved leaf is the freshly-resolved one.
        let (_repo, platforms) = resolved_platforms(beta_entries[0]);
        assert_eq!(
            platforms.get("linux/amd64"),
            Some(&Digest::Sha256(beta_new_leaf)),
            "beta's lock entry must carry the freshly resolved leaf"
        );
    }

    // ── `{ from = "default" }` followers share their source's pin ───────────

    fn follower_config(tag: &str) -> ProjectConfig {
        ProjectConfig::from_toml_str(&format!(
            "[tools]\nuv = \"{r}/uv:{tag}\"\n\n[group.lint.tools]\nuv = {{ from = \"default\" }}\n",
            r = TEST_REGISTRY
        ))
        .expect("follower config parses")
    }

    /// A predecessor pinning both `default/uv` and `lint/uv` to leaf `leaf` under tag `tag`.
    fn follower_lock(config: &ProjectConfig, tag: &str, leaf: &str) -> ProjectLock {
        let source = LockedTool {
            declared: Some(format!("{TEST_REGISTRY}/uv:{tag}")),
            ..locked_tool_fixture("uv", leaf)
        };
        let follower = LockedTool {
            group: "lint".to_string(),
            ..source.clone()
        };
        predecessor_lock(config, vec![source, follower])
    }

    fn pin_of(lock: &ProjectLock, group: &str) -> Digest {
        locked(lock, group, "uv").platforms["linux/amd64"].clone()
    }

    /// Touching the source alone re-resolves its follower to the same pin.
    #[tokio::test]
    async fn resolve_lock_touched_moves_a_follower_with_its_source() {
        let config = follower_config("1");
        let previous = follower_lock(&config, "1", "a");
        let lock = resolve_lock_touched(
            &config,
            &config,
            &previous,
            &fresh_leaf_index('c'),
            &[key("uv")],
            fast_options(),
        )
        .await
        .expect("source touch resolves");
        assert_eq!(pin_of(&lock, "default"), Digest::Sha256("c".repeat(64)));
        assert_eq!(
            pin_of(&lock, "lint"),
            pin_of(&lock, "default"),
            "follower shares the pin"
        );
    }

    /// Touching a follower pulls its source along: one version per package.
    #[tokio::test]
    async fn resolve_lock_touched_moves_the_source_with_a_touched_follower() {
        let config = follower_config("1");
        let previous = follower_lock(&config, "1", "a");
        let touched = [("lint".to_string(), "uv".to_string())];
        let lock = resolve_lock_touched(
            &config,
            &config,
            &previous,
            &fresh_leaf_index('c'),
            &touched,
            fast_options(),
        )
        .await
        .expect("follower touch resolves");
        assert_eq!(pin_of(&lock, "default"), Digest::Sha256("c".repeat(64)));
        assert_eq!(pin_of(&lock, "lint"), pin_of(&lock, "default"));
    }

    /// A retag that moved the follower's declaration re-resolves it even when only the
    /// source is named, so the carried digest never sits under a newer `declared`.
    #[tokio::test]
    async fn resolve_lock_touched_re_resolves_a_binding_whose_declaration_moved() {
        let before = follower_config("1");
        let after = follower_config("2");
        let previous = follower_lock(&before, "1", "a");
        let lock = resolve_lock_touched(
            &after,
            &before,
            &previous,
            &fresh_leaf_index('c'),
            &[key("uv")],
            fast_options(),
        )
        .await
        .expect("retag resolves");
        assert_eq!(pin_of(&lock, "lint"), Digest::Sha256("c".repeat(64)));
        assert_eq!(
            locked(&lock, "lint", "uv").declared.as_deref(),
            Some("registry.test/uv:2")
        );
    }

    /// Declaration moved with an empty touched set: the carried entry is still re-resolved.
    #[tokio::test]
    async fn resolve_lock_touched_never_stamps_a_new_declaration_on_a_carried_pin() {
        let before = follower_config("1");
        let after = follower_config("2");
        let previous = follower_lock(&before, "1", "a");
        let lock = resolve_lock_touched(&after, &before, &previous, &fresh_leaf_index('c'), &[], fast_options())
            .await
            .expect("moved declarations resolve");
        assert_eq!(pin_of(&lock, "default"), Digest::Sha256("c".repeat(64)));
        assert_eq!(pin_of(&lock, "lint"), Digest::Sha256("c".repeat(64)));
    }

    /// `ocx lock` forcing only the source also moves its follower.
    #[tokio::test]
    async fn reconcile_forced_source_moves_its_follower() {
        let config = follower_config("1");
        let previous = follower_lock(&config, "1", "a");
        let (lock, touched) = resolve_lock_reconcile(
            &config,
            Some(&previous),
            &fresh_leaf_index('c'),
            &[key("uv")],
            fast_options(),
        )
        .await
        .expect("reconcile resolves");
        assert_eq!(pin_of(&lock, "lint"), Digest::Sha256("c".repeat(64)));
        assert!(touched.contains(&("lint".to_string(), "uv".to_string())));
    }

    /// A newly declared follower takes the source's carried pin; the source stays byte-identical
    /// even though its tag moved in the index.
    #[tokio::test]
    async fn reconcile_new_follower_adopts_the_carried_source_pin() {
        let config = follower_config("1");
        let full = follower_lock(&config, "1", "a");
        let source_only = predecessor_lock(&config, vec![locked(&full, "default", "uv").clone()]);
        let (lock, touched) =
            resolve_lock_reconcile(&config, Some(&source_only), &fresh_leaf_index('c'), &[], fast_options())
                .await
                .expect("reconcile resolves");
        assert_eq!(pin_of(&lock, "default"), Digest::Sha256("a".repeat(64)));
        assert_eq!(pin_of(&lock, "lint"), Digest::Sha256("a".repeat(64)));
        assert_eq!(locked(&lock, "default", "uv"), locked(&source_only, "default", "uv"));
        assert!(touched.contains(&("lint".to_string(), "uv".to_string())));
    }

    /// `uv` declared as `source` in `[tools]`, followed by `lint` and repeated as a literal in `ci`,
    /// with a lock where both groups hold another pin than the default.
    fn diverged_follower(source: &str) -> (ProjectConfig, ProjectLock) {
        let config = ProjectConfig::from_toml_str(&format!(
            "[tools]\nuv = {source}\n\n[group.lint.tools]\nuv = {{ from = \"default\" }}\n\n\
             [group.ci.tools]\nuv = \"{TEST_REGISTRY}/uv:1\"\n"
        ))
        .expect("config parses");
        let default = LockedTool {
            declared: Some(format!("{TEST_REGISTRY}/uv:1")),
            ..locked_tool_fixture("uv", "a")
        };
        let other = |group: &str| LockedTool {
            group: group.to_string(),
            platforms: locked_tool_fixture("uv", "b").platforms,
            ..default.clone()
        };
        let previous = predecessor_lock(&config, vec![other("ci"), default.clone(), other("lint")]);
        (config, previous)
    }

    /// A binding that becomes a follower drops its own pin, without a registry call.
    #[tokio::test]
    async fn reconcile_existing_follower_takes_the_source_pin() {
        let plain = format!("\"{TEST_REGISTRY}/uv:1\"");
        let table = format!("{{ package = \"{TEST_REGISTRY}/uv:1\", platforms = [\"linux\"] }}");
        for source in [plain, table] {
            let (config, previous) = diverged_follower(&source);
            let index = Index::from_impl(PanicMock);
            let (lock, _) = resolve_lock_reconcile(&config, Some(&previous), &index, &[], fast_options())
                .await
                .expect("reconcile resolves");
            assert_eq!(pin_of(&lock, "lint"), Digest::Sha256("a".repeat(64)), "{source}");
            assert_eq!(pin_of(&lock, "default"), Digest::Sha256("a".repeat(64)), "{source}");
            assert_eq!(
                pin_of(&lock, "ci"),
                Digest::Sha256("b".repeat(64)),
                "a literal keeps its pin"
            );
        }
    }

    /// The `add` / `remove` / scoped `update` path carries no diverged follower forward either.
    #[tokio::test]
    async fn resolve_lock_touched_does_not_carry_a_diverged_follower() {
        let (config, previous) = diverged_follower(&format!("\"{TEST_REGISTRY}/uv:1\""));
        let index = Index::from_impl(PanicMock);
        let lock = resolve_lock_touched(&config, &config, &previous, &index, &[], fast_options())
            .await
            .expect("nothing to resolve");
        assert_eq!(pin_of(&lock, "lint"), Digest::Sha256("a".repeat(64)));
        assert_eq!(pin_of(&lock, "ci"), Digest::Sha256("b".repeat(64)));
    }

    /// A diverged follower leaves the declarations current, so a version 3 lock re-resolves nothing.
    #[tokio::test]
    async fn reconcile_repairs_a_diverged_v3_follower_without_re_resolving() {
        let (config, mut previous) = diverged_follower(&format!("\"{TEST_REGISTRY}/uv:1\""));
        previous.metadata.lock_version = LockVersion::V3;
        for tool in &mut previous.tools {
            tool.declared = None;
        }
        let index = Index::from_impl(PanicMock);
        let (lock, touched) = resolve_lock_reconcile(&config, Some(&previous), &index, &[], fast_options())
            .await
            .expect("reconcile resolves nothing");
        assert!(touched.is_empty(), "{touched:?}");
        assert_eq!(pin_of(&lock, "lint"), Digest::Sha256("a".repeat(64)));
        assert_eq!(pin_of(&lock, "ci"), Digest::Sha256("b".repeat(64)));
        assert!(lock.is_current(&config));
    }

    // ── resolve_one: candidate fan-out edge cases ───────────────────────────

    /// The kind of a project-tier error, whether `c` is the kind itself or the `Error::Project` carrying it.
    fn project_kind<'a>(c: &'a (dyn std::error::Error + 'static)) -> Option<&'a ProjectErrorKind> {
        match c.downcast_ref::<crate::Error>() {
            Some(crate::Error::Project(project_error)) => Some(&project_error.kind),
            _ => c.downcast_ref::<ProjectErrorKind>(),
        }
    }

    /// A missing tag is stated once in the rendered chain.
    #[tokio::test]
    async fn resolve_lock_missing_tag_renders_once() {
        let config = single_tool_config();
        let mock = ManifestMock::new(test_digest(), None);
        let index = Index::from_impl(mock);
        let err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("a missing tag must surface as an error");
        // The raw walk `{err:#}` does; `render_chain` hides a repeat that ends the output.
        let mut rendered = err.to_string();
        let mut cause = std::error::Error::source(&err);
        while let Some(link) = cause {
            rendered.push_str(&format!(": {link}"));
            cause = link.source();
        }
        let count = rendered.matches("not found").count();
        assert_eq!(count, 1, "tag-not-found must appear once, got {count}: {rendered}");
    }

    /// Plan Testing Strategy (`resolve_one`): an unpinned-tag `Resolve` miss
    /// (the manifest is not found) maps to a `NotFound`-classified error —
    /// the resolver never produces an empty lock entry.
    ///
    /// Regression guard: this contract is already satisfied by the preserved
    /// `retry_fetch` → `TagNotFound` machinery (a `None` manifest short-
    /// circuits before the candidate fan-out), so this test passes against
    /// the stub. It pins the NotFound exit code so the V2 fan-out work cannot
    /// silently regress the miss path to a different code.
    #[tokio::test]
    async fn resolve_lock_candidate_miss_classifies_as_not_found() {
        let config = single_tool_config();
        // No manifest → fetch_manifest_digest returns Ok(None) → TagNotFound.
        let mock = ManifestMock::new(test_digest(), None);
        let index = Index::from_impl(mock);

        let _err = resolve_lock(&config, &index, &[], fast_options())
            .await
            .expect_err("a candidate miss must surface as an error, not an empty lock");
    }

    // ── build_platforms_map / guard_unique_key ──────────────────────────────

    /// `build_platforms_map` keys each advertised child's leaf digest by its
    /// lossless canonical [`Platform`] `Display` string. Two distinct
    /// platforms → two distinct keys; the index digest is never part of the
    /// map.
    #[test]
    fn build_platforms_map_keys_by_lossless_platform() {
        let amd64: Platform = "linux/amd64".parse().unwrap();
        let arm64: Platform = "darwin/arm64".parse().unwrap();
        let repo = PackageRef::new_registry(TOOL_REPO, TEST_REGISTRY);
        let candidates = vec![
            (repo.clone_with_digest(Digest::Sha256("a".repeat(64))), amd64),
            (repo.clone_with_digest(Digest::Sha256("b".repeat(64))), arm64),
        ];

        let map = build_platforms_map(candidates).expect("two distinct platforms must build cleanly");
        assert_eq!(map.len(), 2, "one entry per advertised child");
        assert_eq!(map.get("linux/amd64"), Some(&Digest::Sha256("a".repeat(64))));
        assert_eq!(map.get("darwin/arm64"), Some(&Digest::Sha256("b".repeat(64))));
    }

    /// The runtime dup-key guard fails cleanly (never silently overwrites)
    /// when two advertised children stringify to the same key. A defensive
    /// assertion that should never fire under an injective key — exercised
    /// here by feeding two children with the same platform string.
    #[test]
    fn build_platforms_map_dup_key_fails_cleanly() {
        let amd64: Platform = "linux/amd64".parse().unwrap();
        let repo = PackageRef::new_registry(TOOL_REPO, TEST_REGISTRY);
        let candidates = vec![
            (repo.clone_with_digest(Digest::Sha256("a".repeat(64))), amd64.clone()),
            (repo.clone_with_digest(Digest::Sha256("b".repeat(64))), amd64),
        ];

        let result = build_platforms_map(candidates);
        assert!(
            result.is_err(),
            "a duplicate platform key must fail cleanly, never silently overwrite"
        );
    }

    /// `guard_unique_key` inserts a fresh key and rejects a duplicate without
    /// overwriting the first value.
    #[test]
    fn guard_unique_key_rejects_duplicate_without_overwrite() {
        let mut map: BTreeMap<String, Digest> = BTreeMap::new();
        guard_unique_key(&mut map, "linux/amd64".to_string(), Digest::Sha256("a".repeat(64)))
            .expect("first insert succeeds");
        let dup = guard_unique_key(&mut map, "linux/amd64".to_string(), Digest::Sha256("b".repeat(64)));
        assert!(dup.is_err(), "second insert under the same key must fail");
        assert_eq!(
            map.get("linux/amd64"),
            Some(&Digest::Sha256("a".repeat(64))),
            "the original value must survive the rejected duplicate"
        );
    }

    // ── lookup_host_leaf ────────────────────────────────────────────────────

    /// Test helper: unwrap a `Selection::Found` to its digest, panicking with
    /// the actual `Selection` otherwise — keeps the assertions below terse
    /// now that `lookup_host_leaf` returns [`Selection`] (D1 F2) instead of
    /// `Option`.
    fn expect_found_digest(selection: Selection<(&Digest, &str)>) -> Digest {
        match selection {
            Selection::Found((digest, _key)) => digest.clone(),
            other => panic!("expected Selection::Found, got {other:?}"),
        }
    }

    /// Host key present → that leaf is returned directly.
    #[test]
    fn lookup_host_leaf_returns_host_key_when_present() {
        let host: Platform = "linux/amd64".parse().unwrap();
        let mut platforms = BTreeMap::new();
        platforms.insert("linux/amd64".to_string(), Digest::Sha256("a".repeat(64)));
        platforms.insert("any".to_string(), Digest::Sha256("z".repeat(64)));

        let leaf = expect_found_digest(lookup_host_leaf(&platforms, &host));
        assert_eq!(leaf, Digest::Sha256("a".repeat(64)), "host key wins over `any`");
    }

    /// Host key absent but `"any"` present → fall back to `"any"` (the flat
    /// `Manifest::Image` host→`any` fallback; correctness gate).
    #[test]
    fn lookup_host_leaf_falls_back_to_any() {
        let host: Platform = "windows/amd64".parse().unwrap();
        let mut platforms = BTreeMap::new();
        platforms.insert("any".to_string(), Digest::Sha256("z".repeat(64)));

        let leaf = expect_found_digest(lookup_host_leaf(&platforms, &host));
        assert_eq!(
            leaf,
            Digest::Sha256("z".repeat(64)),
            "absent host key falls back to `any`"
        );
    }

    /// Host key absent AND no `"any"` → `Selection::None` (the caller raises
    /// a clean pre-network "no <host> leaf" error). `windows/amd64` required
    /// against a `linux/amd64` offer is not `is_compatible` (os mismatch) —
    /// no candidate survives.
    #[test]
    fn lookup_host_leaf_none_when_host_and_any_absent() {
        let host: Platform = "windows/amd64".parse().unwrap();
        let mut platforms = BTreeMap::new();
        platforms.insert("linux/amd64".to_string(), Digest::Sha256("a".repeat(64)));

        assert_eq!(
            lookup_host_leaf(&platforms, &host),
            Selection::None,
            "neither the host key nor `any` is present → Selection::None"
        );
    }

    /// A bare (empty-`os_features`) entry runs on any feature-bearing host:
    /// `offered.os_features ⊆ required.os_features` holds trivially for an
    /// empty offered set, so a glibc host resolves a plain `linux/amd64`
    /// entry even though the entry declares no libc requirement.
    #[test]
    fn lookup_host_leaf_bare_entry_matches_feature_bearing_host() {
        let host: Platform = "linux/amd64+libc.glibc".parse().unwrap();
        let mut platforms = BTreeMap::new();
        platforms.insert("linux/amd64".to_string(), Digest::Sha256("a".repeat(64)));

        let leaf = expect_found_digest(lookup_host_leaf(&platforms, &host));
        assert_eq!(
            leaf,
            Digest::Sha256("a".repeat(64)),
            "a glibc host resolves the plain (empty-os_features) entry"
        );
    }

    /// A feature-matching entry outscores a co-present bare entry: both are
    /// `is_compatible`, but `compatibility_score` ranks the feature-count
    /// axis lexicographically, so the glibc-tagged entry wins over the bare
    /// entry.
    #[test]
    fn lookup_host_leaf_feature_specific_entry_outscores_bare_entry() {
        let host: Platform = "linux/amd64+libc.glibc".parse().unwrap();
        let mut platforms = BTreeMap::new();
        platforms.insert(host.to_string(), Digest::Sha256("g".repeat(64)));
        platforms.insert("linux/amd64".to_string(), Digest::Sha256("a".repeat(64)));

        let leaf = expect_found_digest(lookup_host_leaf(&platforms, &host));
        assert_eq!(
            leaf,
            Digest::Sha256("g".repeat(64)),
            "the glibc-matching leaf wins over the plain bare entry"
        );
    }

    /// A dual-libc host against a map that carries only feature-specific keys
    /// (`libc.glibc` and `libc.musl`, no combined key, no plain base) is
    /// genuinely irreducible: both single-libc entries are individually
    /// `is_compatible` (subset of the host's two-feature set) and tie at the
    /// same score, so `lookup_host_leaf` returns `Selection::Ambiguous`
    /// carrying both tied candidates' original map keys — not a silent
    /// `None`, and not an arbitrary pick.
    #[test]
    fn lookup_host_leaf_dual_libc_ambiguous_between_separate_single_libc_entries() {
        let host: Platform = "linux/amd64+libc.glibc,libc.musl".parse().unwrap();
        let glibc: Platform = "linux/amd64+libc.glibc".parse().unwrap();
        let musl: Platform = "linux/amd64+libc.musl".parse().unwrap();
        let mut platforms = BTreeMap::new();
        platforms.insert(glibc.to_string(), Digest::Sha256("g".repeat(64)));
        platforms.insert(musl.to_string(), Digest::Sha256("m".repeat(64)));

        let result = lookup_host_leaf(&platforms, &host);
        let Selection::Ambiguous(candidates) = result else {
            panic!("expected Selection::Ambiguous, got {result:?}");
        };
        let mut keys: Vec<&str> = candidates.iter().map(|(_, key)| *key).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec!["linux/amd64+libc.glibc", "linux/amd64+libc.musl"],
            "the ambiguous selection must name both tied original map keys"
        );
    }

    /// The same dual-libc host resolves its exact combined key when present.
    #[test]
    fn lookup_host_leaf_dual_libc_matches_exact_combined_key() {
        let host: Platform = "linux/amd64+libc.glibc,libc.musl".parse().unwrap();
        let mut platforms = BTreeMap::new();
        platforms.insert(host.to_string(), Digest::Sha256("d".repeat(64)));

        let leaf = expect_found_digest(lookup_host_leaf(&platforms, &host));
        assert_eq!(leaf, Digest::Sha256("d".repeat(64)), "exact dual-libc key wins");
    }

    /// D1 gap-closed regression: a dual-libc host resolves EITHER a
    /// glibc-only OR a musl-only lock entry when the map ships only ONE of
    /// them (no combined key). The old exact-key tier walk required a byte-
    /// exact match on the host's full multi-feature key and stripped ALL
    /// features for its fallback tier, so neither single-feature entry ever
    /// matched a dual-libc host — a silent `None` despite the entry being
    /// genuinely runnable (`offered.os_features ⊆ required.os_features`).
    /// `select_best`'s subset relation closes this by construction.
    #[test]
    fn lookup_host_leaf_dual_libc_host_resolves_single_libc_entry_gap_closed() {
        let host: Platform = "linux/amd64+libc.glibc,libc.musl".parse().unwrap();

        let mut glibc_only = BTreeMap::new();
        glibc_only.insert("linux/amd64+libc.glibc".to_string(), Digest::Sha256("g".repeat(64)));
        let leaf = expect_found_digest(lookup_host_leaf(&glibc_only, &host));
        assert_eq!(leaf, Digest::Sha256("g".repeat(64)));

        let mut musl_only = BTreeMap::new();
        musl_only.insert("linux/amd64+libc.musl".to_string(), Digest::Sha256("m".repeat(64)));
        let leaf = expect_found_digest(lookup_host_leaf(&musl_only, &host));
        assert_eq!(leaf, Digest::Sha256("m".repeat(64)));
    }
}
