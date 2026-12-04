// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx package announce` orchestration: updates one package's entry in the
//! `ocx-sh/index` repository (`adr_announce_publisher_surface.md`).
//! "Reference parity" means matching `ocx-sh/index` `bot/cli/announce.py`.
//!
//! The SSRF guard runs before the first registry request; `OCX_ANNOUNCE_TOKEN`
//! reaches only the passed-in [`Forge`](crate::forge::Forge).

pub mod error;
pub(crate) mod pipeline;
pub mod request;

pub use error::AnnounceError;
pub use request::{AnnounceOutcome, AnnounceRequest, AnnounceStatus, AnnounceTarget, BranchStateKind, TagSelection};

use std::collections::BTreeMap;

use futures::stream::{self, StreamExt};
use serde_json::Value;

use crate::forge::{
    BranchComparison, CommitBase, FileChange, Forge, Mergeability, PullRequest, PushAccess, RefUpdate, RepoCoordinate,
};
use ocx_index::serialize_root;
use ocx_package::publisher::Publisher;

/// The main branch of the index repository.
const INDEX_BASE_REF: &str = "main";

/// How many object reads the no-op probe keeps in flight against the forge.
const OBJECT_PROBE_CONCURRENCY: usize = 8;

/// Announce one package.
///
/// # Errors
///
/// [`AnnounceError::ForgeRequired`] when `forge` is `None`, since every mode
/// reads the committed root through it; otherwise an unclaimed package, an
/// SSRF-forbidden host, an unresolvable curated tag, a yank/unyank input error,
/// or any forge or filesystem failure.
pub async fn announce(
    publisher: &Publisher,
    forge: Option<&dyn Forge>,
    request: AnnounceRequest,
) -> Result<AnnounceOutcome, AnnounceError> {
    let forge = forge.ok_or(AnnounceError::ForgeRequired)?;
    let package = request.package.repository().to_string();
    let root_path = crate::claim::root_path(&package);
    let branch = format!("indexbot-announce-{}", package.replace('/', "-"));
    // Seeded here, not in the one arm that probes, or every other run reports no capability rows.
    let mut capability_checks = PushAccess::skipped_all();

    // Before any forge or registry work: a rerun prune that selected nothing writes an empty tags file.
    if matches!(request.curated, TagSelection::UnionFile(_))
        && request.yank.is_empty()
        && request.unyank.is_empty()
        && let Ok(pipeline::ResolvedTags {
            tags: given,
            reserved_dropped,
        }) = pipeline::resolve_curated_tags(&request.curated, &[], &[])
        && given.is_empty()
    {
        return Ok(AnnounceOutcome {
            package,
            status: AnnounceStatus::Unchanged,
            pull_request: None,
            fork: None,
            written_paths: Vec::new(),
            reserved_tags_dropped: reserved_dropped,
            desc_status: AnnounceStatus::Unchanged,
            branch: match request.target {
                AnnounceTarget::Out(_) => String::new(),
                AnnounceTarget::Fork(_) | AnnounceTarget::Direct => branch,
            },
            capability_checks,
            removed: Vec::new(),
            durable_missing: Vec::new(),
            branch_state: None,
            base_sha: None,
            ref_update: None,
            carried: Vec::new(),
        });
    }

    // Endpoints come from the fork's real identity, since `--fork` may name one renamed away from upstream.
    // Read-only `find_fork`, never `ensure_fork`: an unchanged run must not create a fork.
    let fork_target = match &request.target {
        AnnounceTarget::Fork(target) => Some(target),
        AnnounceTarget::Direct | AnnounceTarget::Out(_) => None,
    };
    let existing_fork = match fork_target {
        Some(target) => forge.find_fork(&request.index_repo, target).await?,
        None => None,
    };
    let branch_repo = match &request.target {
        AnnounceTarget::Direct => Some(request.index_repo.clone()),
        AnnounceTarget::Fork(_) => existing_fork.as_ref().map(|fork| fork.coordinate(&request.index_repo)),
        AnnounceTarget::Out(_) => None,
    };

    let branch_state = resolve_branch_state(forge, &request.index_repo, branch_repo.as_ref(), &branch).await?;

    let root_read = read_committed_root(
        forge,
        &request.index_repo,
        branch_repo.as_ref(),
        &branch_state,
        &root_path,
        &branch,
    )
    .await?;
    let committed_bytes = pipeline::require_root(&package, &root_path, &root_read.base_ref, root_read.bytes)?;
    let mut committed_root: Value =
        serde_json::from_slice(&committed_bytes).map_err(|source| AnnounceError::RootParse {
            path: root_path.clone(),
            source,
        })?;
    if !committed_root.is_object() {
        return Err(AnnounceError::RootNotObject { path: root_path });
    }
    // A root whose `name` differs or is absent is another package's entry, which announcing would rewrite.
    let expected_name = crate::claim::root_name(&request.package);
    let committed_name = committed_root.get("name").and_then(Value::as_str).unwrap_or_default();
    if committed_name != expected_name {
        return Err(AnnounceError::RootNameMismatch {
            path: root_path,
            committed: committed_name.to_string(),
            expected: expected_name,
        });
    }
    // The carry below rewrites `committed_root`; the closure check needs the base as the index holds it.
    let base_root = committed_root.clone();
    // `committed_bytes` stays the base's bytes: comparing against the carried root would report
    // `unchanged` on exactly the stale runs this rebuild must unfreeze.
    let carried_names = root_read
        .carried
        .as_ref()
        .map(|head| pipeline::carry_branch_tags(&mut committed_root, &head.tags))
        .unwrap_or_default();

    // One timestamp for the whole run, race retry included, so every written object agrees.
    let now = pipeline::current_timestamp();
    let Rebuilt {
        root: new_root,
        root_bytes: new_root_bytes,
        files,
        observed,
        mut reserved_dropped,
        desc_updated,
        mut removed,
        mut durable_missing,
        mut dropped_carried,
        mut carried,
        body,
    } = observe_and_rebuild(
        publisher,
        forge,
        RootBase {
            root: &committed_root,
            repo: &root_read.repo,
            sha: &root_read.base_sha,
            carried: root_read.carried.as_ref().map(|head| CarriedRows {
                head,
                tags: &carried_names,
                held: &base_root,
            }),
            ref_update: branch_state.ref_update(),
        },
        &request,
        &now,
        &root_path,
        &package,
    )
    .await?;
    refuse_unwritten_refs(
        forge,
        &root_read.repo,
        &root_read.base_sha,
        &package,
        &new_root,
        &base_root,
        &files,
    )
    .await?;
    let mut desc_status = AnnounceStatus::from_changed(desc_updated);

    let mut unchanged = new_root_bytes == committed_bytes && pipeline::new_cas_count(&committed_root, &observed) == 0;
    // Only a run about to report `unchanged` pays the probe: the root can match while the base lacks an object.
    if unchanged && has_object_absent_at(forge, &root_read.repo, &root_read.base_sha, &root_path, &files).await? {
        unchanged = false;
    }
    let mut status = if unchanged {
        AnnounceStatus::Unchanged
    } else {
        AnnounceStatus::Updated
    };
    // Reported once, from the pass that stands: a race retry rebuilds and may drop the same tag again.
    if unchanged || matches!(request.target, AnnounceTarget::Out(_)) {
        warn_dropped_carried(&dropped_carried);
    }
    let title = format!("announce: curate {package}");
    // The commit alone carries the run URL: the request body is also a push option, which admits no link.
    let run = request
        .run_url
        .as_deref()
        .map(|url| format!("\nRun: {url}\n"))
        .unwrap_or_default();
    let message = format!("{title}\n\n{body}{run}");

    match &request.target {
        AnnounceTarget::Out(directory) => {
            // Writes even when unchanged, or `announce --output dir && publish dir` publishes an empty directory.
            // An empty `--tags-file` never reaches here: that run exits 0 without writing.
            let written_paths = pipeline::write_out(directory, &files).await?;
            Ok(AnnounceOutcome {
                package,
                status,
                pull_request: None,
                fork: None,
                written_paths,
                reserved_tags_dropped: reserved_dropped,
                desc_status,
                branch: String::new(),
                capability_checks,
                removed,
                durable_missing,
                branch_state: None,
                base_sha: Some(root_read.base_sha),
                ref_update: None,
                carried,
            })
        }
        AnnounceTarget::Fork(_) | AnnounceTarget::Direct => {
            if unchanged {
                // A prior run may have committed without opening its pull request, stranding the update.
                if let BranchState::Stale(pull_request) = &branch_state {
                    refuse_if_unmergeable(forge, &request.index_repo, &branch_state, &branch).await?;
                    warn_if_foreign_author(forge, pull_request).await;
                    return Ok(AnnounceOutcome {
                        package,
                        status,
                        pull_request: Some(pull_request.clone()),
                        fork: existing_fork,
                        written_paths: Vec::new(),
                        reserved_tags_dropped: reserved_dropped,
                        desc_status,
                        branch: branch.clone(),
                        capability_checks: capability_checks.clone(),
                        removed,
                        durable_missing,
                        branch_state: Some(branch_state.kind()),
                        base_sha: Some(root_read.base_sha),
                        ref_update: None,
                        carried,
                    });
                }
                // `branch_sha` is `Some` only for `Live`.
                if let Some(repo) = &branch_repo
                    && root_read.branch_sha.is_some()
                {
                    let pull_request = forge
                        .open_or_update_pull_request(&request.index_repo, repo, &branch, INDEX_BASE_REF, &title, &body)
                        .await?;
                    warn_if_foreign_author(forge, &pull_request).await;
                    return Ok(AnnounceOutcome {
                        package,
                        status,
                        pull_request: Some(pull_request),
                        fork: existing_fork,
                        written_paths: Vec::new(),
                        reserved_tags_dropped: reserved_dropped,
                        desc_status,
                        branch: branch.clone(),
                        capability_checks: capability_checks.clone(),
                        removed,
                        durable_missing,
                        branch_state: Some(branch_state.kind()),
                        base_sha: Some(root_read.base_sha),
                        ref_update: None,
                        carried,
                    });
                }
                // No other state carries unmerged work; opening a request here yields a spent branch's unmergeable one.
                return Ok(AnnounceOutcome {
                    package,
                    status,
                    pull_request: None,
                    fork: None,
                    written_paths: Vec::new(),
                    reserved_tags_dropped: reserved_dropped,
                    desc_status,
                    branch: branch.clone(),
                    capability_checks: capability_checks.clone(),
                    removed,
                    durable_missing,
                    branch_state: Some(branch_state.kind()),
                    base_sha: Some(root_read.base_sha),
                    ref_update: None,
                    carried,
                });
            }
            // After the unchanged return, so a no-op run neither creates a fork nor demands push permission.
            let (commit_repo, fork) = match fork_target {
                Some(target) => {
                    let fork = match existing_fork {
                        Some(fork) => fork,
                        None => forge.ensure_fork(&request.index_repo, Some(&target.namespace)).await?,
                    };
                    let coordinate = fork.coordinate(&request.index_repo);
                    // The commit parents off an upstream SHA the fork may lack until `sync_fork` lands it.
                    forge.sync_fork(&coordinate, INDEX_BASE_REF).await;
                    (coordinate, Some(fork))
                }
                None => {
                    capability_checks = forge.ensure_push_access(&request.index_repo).await?;
                    (request.index_repo.clone(), None)
                }
            };
            // A non-accumulating run bases on upstream `main`, never the fork's lagging copy,
            // which would re-propose content the index already has.
            let (base_repo, base_branch) = match root_read.branch_sha {
                Some(_) => (commit_repo.clone(), branch.as_str()),
                None => (request.index_repo.clone(), INDEX_BASE_REF),
            };
            let base_sha = root_read.base_sha;
            let mut committed_base_sha = base_sha.clone();
            // INFO (the default level) so a lost tag can be traced to the base each announce committed on.
            tracing::info!(
                branch = %branch,
                state = branch_state.kind().as_str(),
                base_ref = %base_branch,
                base_sha = %base_sha,
                ref_update = ?branch_state.ref_update(),
                "committing the announce"
            );
            let first_attempt = match forge
                .commit_files(
                    &commit_repo,
                    &branch,
                    CommitBase {
                        repo: &base_repo,
                        sha: &base_sha,
                        branch: base_branch,
                    },
                    &message,
                    &files,
                    branch_state.ref_update(),
                )
                .await
            {
                // Under `git` the push happens here, not in `commit_files`, so the race retry must cover this call.
                Ok(_) => {
                    forge
                        .open_or_update_pull_request(
                            &request.index_repo,
                            &commit_repo,
                            &branch,
                            INDEX_BASE_REF,
                            &title,
                            &body,
                        )
                        .await
                }
                Err(error) => Err(error),
            };
            let pull_request = match first_attempt {
                Ok(pull_request) => pull_request,
                // One race, two spellings (`api` refuses the fast-forward, `git` loses the lease): match both
                // or one transport exits 75 where the other retries.
                Err(crate::forge::ForgeError::NonFastForward { .. } | crate::forge::ForgeError::StaleLease { .. }) => {
                    // A rebuild lost to `main` moving; re-reading the branch head would make it accumulate-on-stale.
                    let branch_head = match branch_state.ref_update() {
                        // Keyed on `ref_update()`, not `branch_sha` (also `None` for `Absent`), or a raced
                        // `Absent` run re-reads `main` and is refused forever (exit 75).
                        RefUpdate::FastForward | RefUpdate::Accumulate => {
                            forge.get_ref_sha(&commit_repo, &format!("heads/{branch}")).await?
                        }
                        RefUpdate::Reset => None,
                    };
                    // No branch head (a rebuild, or no branch yet): the index `main` is the only head to re-read.
                    let (retry_repo, retry_branch, head_sha) = match branch_head {
                        Some(sha) => (&commit_repo, branch.as_str(), sha),
                        None => {
                            let sha = forge
                                .get_ref_sha(&request.index_repo, &format!("heads/{INDEX_BASE_REF}"))
                                .await?
                                .ok_or_else(|| AnnounceError::MissingBaseRef {
                                    repo: request.index_repo.full_path(),
                                })?;
                            (&request.index_repo, INDEX_BASE_REF, sha)
                        }
                    };
                    let head_bytes = forge
                        .get_file_contents(retry_repo, &root_path, &head_sha)
                        .await?
                        .ok_or_else(|| AnnounceError::MissingHeadRoot {
                            repo: retry_repo.full_path(),
                            path: root_path.clone(),
                            sha: head_sha.clone(),
                        })?;
                    let mut head_root: Value =
                        serde_json::from_slice(&head_bytes).map_err(|source| AnnounceError::RootParse {
                            path: root_path.clone(),
                            source,
                        })?;
                    let head_base_root = head_root.clone();
                    // Skipping the carry would drop on the retry the stale tags the first attempt carried.
                    let carried_names = root_read
                        .carried
                        .as_ref()
                        .map(|head| pipeline::carry_branch_tags(&mut head_root, &head.tags))
                        .unwrap_or_default();
                    let merged = observe_and_rebuild(
                        publisher,
                        forge,
                        RootBase {
                            root: &head_root,
                            repo: retry_repo,
                            sha: &head_sha,
                            carried: root_read.carried.as_ref().map(|head| CarriedRows {
                                head,
                                tags: &carried_names,
                                held: &head_base_root,
                            }),
                            ref_update: branch_state.ref_update(),
                        },
                        &request,
                        &now,
                        &root_path,
                        &package,
                    )
                    .await?;
                    refuse_unwritten_refs(
                        forge,
                        retry_repo,
                        &head_sha,
                        &package,
                        &merged.root,
                        &head_base_root,
                        &merged.files,
                    )
                    .await?;
                    // Replace, never union: only the retry's lists describe what was announced.
                    reserved_dropped = merged.reserved_dropped;
                    removed = merged.removed;
                    durable_missing = merged.durable_missing;
                    dropped_carried = merged.dropped_carried;
                    carried = merged.carried;
                    committed_base_sha = head_sha.clone();
                    desc_status = AnnounceStatus::from_changed(merged.desc_updated);
                    // Identical racing announces regenerate the same bytes; committing would push an empty-diff
                    // commit, a governance threat the index bot flags.
                    let mut merged_unchanged =
                        merged.root_bytes == head_bytes && pipeline::new_cas_count(&head_root, &merged.observed) == 0;
                    if merged_unchanged
                        && has_object_absent_at(forge, retry_repo, &head_sha, &root_path, &merged.files).await?
                    {
                        merged_unchanged = false;
                    }
                    if merged_unchanged {
                        status = AnnounceStatus::Unchanged;
                        // Commits nothing, so a conflicting stale request would otherwise report a benign `unchanged`.
                        refuse_if_unmergeable(forge, &request.index_repo, &branch_state, &branch).await?;
                    } else {
                        // The retry commits on a different base than the first log line named.
                        tracing::info!(
                            branch = %branch,
                            state = branch_state.kind().as_str(),
                            base_ref = %retry_branch,
                            base_sha = %head_sha,
                            ref_update = ?branch_state.ref_update(),
                            retry = true,
                            "committing the announce"
                        );
                        forge
                            // Same `ref_update()`: still CAS-checked, since a third announce could advance the branch.
                            .commit_files(
                                &commit_repo,
                                &branch,
                                CommitBase {
                                    repo: retry_repo,
                                    sha: &head_sha,
                                    branch: retry_branch,
                                },
                                &format!("{title}\n\n{}{run}", merged.body),
                                &merged.files,
                                branch_state.ref_update(),
                            )
                            .await?;
                    }
                    // One retry only: a second rejection propagates as exit 75 and the caller reruns.
                    forge
                        .open_or_update_pull_request(
                            &request.index_repo,
                            &commit_repo,
                            &branch,
                            INDEX_BASE_REF,
                            &title,
                            &merged.body,
                        )
                        .await?
                }
                // Widening the retry to `Err(_)` re-pushes after `MergeRequestUnconfirmed`, whose push already landed.
                Err(other) => return Err(other.into()),
            };
            warn_dropped_carried(&dropped_carried);
            warn_if_foreign_author(forge, &pull_request).await;
            Ok(AnnounceOutcome {
                package,
                status,
                pull_request: Some(pull_request),
                fork,
                written_paths: Vec::new(),
                reserved_tags_dropped: reserved_dropped,
                desc_status,
                branch: branch.clone(),
                capability_checks: capability_checks.clone(),
                removed,
                durable_missing,
                branch_state: Some(branch_state.kind()),
                base_sha: Some(committed_base_sha),
                // A retry that found nothing left to commit moved no ref.
                ref_update: (status == AnnounceStatus::Updated).then(|| branch_state.ref_update()),
                carried,
            })
        }
    }
}

/// The root a regeneration pass runs against and the tree it was read from, kept
/// together so the orphan diff cannot diff one root and probe another's tree.
#[derive(Clone, Copy)]
struct RootBase<'a> {
    /// The committed root, after the branch-tag carry.
    root: &'a Value,
    /// The repository `sha` lives in.
    repo: &'a RepoCoordinate,
    /// The commit `root` was read at.
    sha: &'a str,
    /// The rows carried onto `root` from a stale branch, whose objects only that branch holds.
    carried: Option<CarriedRows<'a>>,
    /// How the commit lands on its branch; `Reset` replaces a stale head.
    ref_update: RefUpdate,
}

/// The stale branch's rows carried onto a base root, and the head holding their objects.
#[derive(Clone, Copy)]
struct CarriedRows<'a> {
    head: &'a BranchHead,
    /// The tags the base root lacked: a shared tag keeps the base row and its object.
    tags: &'a [String],
    /// The base root as the index holds it, before the carry.
    held: &'a Value,
}

/// A stale branch's head: its `tags` object, and where its objects can be read.
struct BranchHead {
    tags: Value,
    repo: RepoCoordinate,
    sha: String,
}

/// One regenerated announce payload.
struct Rebuilt {
    root: Value,
    root_bytes: Vec<u8>,
    /// The root plus every CAS object, committed as one atomic set.
    files: BTreeMap<String, FileChange>,
    observed: Vec<pipeline::Observed>,
    reserved_dropped: Vec<String>,
    /// Whether the `__ocx.desc` observation moved this pass.
    desc_updated: bool,
    removed: Vec<String>,
    durable_missing: Vec<String>,
    /// Carried tags whose object the stale head lacked and the registry no longer serves.
    dropped_carried: Vec<String>,
    /// The carried tags this pass still holds: those it did not drop.
    carried: Vec<String>,
    /// The commit and request body describing this pass's changes.
    body: String,
}

/// One full regeneration pass over `base.root`, producing the atomic file set.
///
/// The race retry reruns all of it against the winning head: replaying the first
/// pass's tag set would delete a tag the winner added.
///
/// # Errors
///
/// Curated-resolution, observe/SSRF and yank/unyank failures.
async fn observe_and_rebuild(
    publisher: &Publisher,
    forge: &dyn Forge,
    base: RootBase<'_>,
    request: &AnnounceRequest,
    now: &str,
    root_path: &str,
    package: &str,
) -> Result<Rebuilt, AnnounceError> {
    let base_root = base.root;
    let base_tags = pipeline::committed_tag_names(base_root);
    // `repository` is remote-controlled: it passes the SSRF guard before any registry request, tag listing included.
    let repository = base_root
        .get("repository")
        .and_then(Value::as_str)
        .ok_or(AnnounceError::RootMissingField { field: "repository" })?;
    let physical = pipeline::guarded_physical(
        repository,
        request.package.registry(),
        &request.trusted_hosts,
        &request.insecure_hosts,
        &ocx_oci::ssrf::proxy_rules(),
    )
    .await?;
    let discovered = match &request.curated {
        TagSelection::FromRegistry => pipeline::list_registry_tags(publisher, &physical).await?,
        TagSelection::Replace(_) | TagSelection::UnionFile(_) | TagSelection::Refresh => Vec::new(),
    };
    let pipeline::ResolvedTags {
        tags: curated,
        reserved_dropped,
    } = pipeline::resolve_curated_tags(&request.curated, &base_tags, &discovered)?;
    let observations = pipeline::observe_curated(publisher, &physical, &curated).await?;
    let mut plan = pipeline::plan_tags(observations, base_root, &request.curated, &physical.display)?;
    let desc = pipeline::observe_desc(publisher, &physical, base_root).await?;
    let mut root = pipeline::regenerate(base_root, &plan, &request.curated, request.ephemeral, now);
    let mut carried_objects = Vec::new();
    let mut dropped_carried = Vec::new();
    if let Some(carried) = base.carried {
        let head = carried.head;
        let needing_object = pipeline::carried_without_held_object(carried.tags, &root, carried.held);
        let fetched = pipeline::fetch_carried_objects(
            forge,
            &head.repo,
            &head.sha,
            package,
            &root,
            &needing_object,
            &plan.observed,
        )
        .await?;
        carried_objects = fetched.found;
        if !fetched.missing.is_empty() {
            // A row whose object the head cannot supply follows the registry instead: named, so a tag
            // confirmed gone leaves rather than keeping a row nothing backs.
            let observations = pipeline::observe_curated(publisher, &physical, &fetched.missing).await?;
            let replan = pipeline::plan_tags(
                observations,
                base_root,
                &TagSelection::Replace(fetched.missing),
                &physical.display,
            )?;
            dropped_carried = replan.removed.clone();
            plan.durable_missing.retain(|tag| !replan.removed.contains(tag));
            plan.observed.extend(replan.observed);
            plan.removed.extend(replan.removed);
            root = pipeline::regenerate(base_root, &plan, &request.curated, request.ephemeral, now);
        }
    }
    // Only a confirmed-absent row may leave under an additive selection; any other loss is refused.
    if matches!(
        request.curated,
        TagSelection::UnionFile(_) | TagSelection::Refresh | TagSelection::FromRegistry
    ) {
        let exempt: Vec<String> = reserved_dropped.iter().chain(&plan.removed).cloned().collect();
        let dropped = pipeline::dropped_committed_tags(&base_tags, &root, &exempt);
        if !dropped.is_empty() {
            return Err(AnnounceError::CommittedTagsDropped {
                path: root_path.to_string(),
                tags: dropped,
            });
        }
    }
    if let Some(updated) = &desc.desc
        && let Some(object) = root.as_object_mut()
    {
        // The schema requires a `desc` key, so this replaces in place and keeps the key order (preserve_order).
        object.insert("desc".to_string(), updated.clone());
    }
    pipeline::apply_yank_markers(&mut root, &request.yank, &request.unyank, &request.yank_reason, now)?;
    // Diffed against the commit's own base, never a second read, or a concurrent writer's objects get swept.
    let orphans = pipeline::orphan_paths(Some(base_root), &root, package, forge, base.repo, base.sha).await?;
    let root_bytes = serialize_root(&root);
    let files = pipeline::build_files(
        root_path,
        &root_bytes,
        package,
        &plan.observed,
        &carried_objects,
        &desc.blobs,
        &orphans,
    );
    let dropped = pipeline::dropped_committed_tags(&base_tags, &root, &plan.removed);
    let mut body = pipeline::change_body(package, base_root, &plan, &dropped);
    // A carried tag the pass then removed is not carried.
    let carried: Vec<String> = base
        .carried
        .map(|carried| {
            carried
                .tags
                .iter()
                .filter(|tag| !plan.removed.contains(tag))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    body.push_str(&pipeline::rebuild_notes(&carried, base.sha, base.ref_update));
    Ok(Rebuilt {
        root,
        root_bytes,
        files,
        observed: plan.observed,
        reserved_dropped,
        desc_updated: desc.desc.is_some(),
        removed: plan.removed,
        durable_missing: plan.durable_missing,
        dropped_carried,
        carried,
        body,
    })
}

/// Refuse a root that references an object `files` does not write and `sha` does not hold.
///
/// Runs before anything is written or pushed, so a hole never reaches the index.
///
/// # Errors
///
/// [`AnnounceError::RootReferencesUnwrittenObject`] when a reference the run introduces has no
/// object anywhere, or any forge failure.
async fn refuse_unwritten_refs(
    forge: &dyn Forge,
    repo: &RepoCoordinate,
    sha: &str,
    package: &str,
    new_root: &Value,
    base_root: &Value,
    files: &BTreeMap<String, FileChange>,
) -> Result<(), AnnounceError> {
    for candidates in pipeline::unput_introduced_refs(new_root, base_root, package, files)? {
        let mut found = false;
        for path in &candidates {
            if forge.get_file_contents(repo, path, sha).await?.is_some() {
                found = true;
                break;
            }
        }
        if !found {
            return Err(AnnounceError::RootReferencesUnwrittenObject {
                path: candidates.join(" or "),
            });
        }
    }
    Ok(())
}

/// Whether `files` writes an object (any `Put` but the root) that `sha` does not hold.
///
/// Root bytes and the observed digests say nothing about the tree: a rerun over a base whose
/// root names an object the tree lost regenerates identical bytes. Reads overlap up to
/// [`OBJECT_PROBE_CONCURRENCY`]; the first absent object answers and drops the reads still pending.
///
/// # Errors
///
/// Any forge failure.
async fn has_object_absent_at(
    forge: &dyn Forge,
    repo: &RepoCoordinate,
    sha: &str,
    root_path: &str,
    files: &BTreeMap<String, FileChange>,
) -> Result<bool, AnnounceError> {
    let mut probes = stream::iter(
        files
            .iter()
            .filter(|(path, change)| path.as_str() != root_path && matches!(change, FileChange::Put(_)))
            .map(|(path, _)| async move {
                forge
                    .get_file_contents(repo, path, sha)
                    .await
                    .map(|held| held.is_none())
            }),
    )
    .buffer_unordered(OBJECT_PROBE_CONCURRENCY);
    while let Some(absent) = probes.next().await {
        if absent? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn warn_dropped_carried(tags: &[String]) {
    for tag in tags {
        tracing::warn!(tag = %tag, "dropped a carried tag: its object is not on the stale branch and the registry no longer serves it");
    }
}

/// Warns when announce reuses an open request that another account opened, since the branch it
/// pushes to is that account's request. An unknown identity (job token, App token, failed lookup)
/// stays silent: warning there would fire on every CI run.
async fn warn_if_foreign_author(forge: &dyn Forge, pull_request: &PullRequest) {
    let Some(author) = pull_request.author.as_deref().filter(|_| pull_request.updated) else {
        return;
    };
    let identity = match forge.authenticated_identity().await {
        Ok(Some(identity)) => identity,
        Ok(None) => return,
        Err(error) => {
            tracing::debug!(%error, "could not read the authenticated identity to compare with the request's author");
            return;
        }
    };
    if !identity.login.eq_ignore_ascii_case(author) {
        tracing::warn!(
            number = pull_request.number,
            %author,
            identity = %identity.login,
            "joining a pull request opened by another account"
        );
    }
}

/// Tripwire: refuse an outcome that moves nothing while its open pull request cannot merge.
///
/// A no-op for every state but [`BranchState::Stale`]; [`Mergeability::Unknown`]
/// passes, and the next run re-asks.
///
/// # Errors
///
/// [`AnnounceError::PullRequestUnmergeable`] on a conflict, or any forge failure.
async fn refuse_if_unmergeable(
    forge: &dyn Forge,
    index_repo: &RepoCoordinate,
    branch_state: &BranchState,
    branch: &str,
) -> Result<(), AnnounceError> {
    let BranchState::Stale(pull_request) = branch_state else {
        return Ok(());
    };
    if matches!(
        forge.pull_request_mergeability(index_repo, pull_request.number).await?,
        Mergeability::Conflicting
    ) {
        return Err(AnnounceError::PullRequestUnmergeable {
            number: pull_request.number,
            url: pull_request.html_url.clone(),
            branch: branch.to_string(),
        });
    }
    Ok(())
}

/// The committed root as read: its bytes (`None` when absent) and where they were read.
struct RootRead {
    bytes: Option<Vec<u8>>,
    /// The announce branch head, `Some` only while the branch is `Live`.
    branch_sha: Option<String>,
    /// The commit the bytes were read at, the only sound commit base: re-resolving
    /// the ref could base the commit on a head whose root was never read.
    base_sha: String,
    /// The repository holding `base_sha`; a SHA alone names no tree to read.
    repo: RepoCoordinate,
    base_ref: String,
    /// The stale branch head's `tags`, merged onto the base root so no tag
    /// announced into the open pull request is lost; `None` unless [`BranchState::Stale`].
    carried: Option<BranchHead>,
}

/// What the per-package announce branch is worth; its name outlives every pull
/// request, so the ref existing says nothing on its own.
enum BranchState {
    /// No announce branch — the first announce for this package.
    Absent,
    /// Unmerged commits that fast-forward onto the base: accumulate, so two
    /// announces before a merge share one pull request.
    Live,
    /// Unmerged commits the base moved away from, with a pull request still open.
    ///
    /// Rebuilt on the base with its tag delta carried: reading its head as the
    /// root reproduces a pre-migration shape as a benign `unchanged` forever.
    Stale(PullRequest),
    /// Carries nothing the base needs (merged, or closed unmerged): rebuild from
    /// the base and repoint the ref.
    Spent,
}

impl BranchState {
    /// The state without its payload.
    fn kind(&self) -> BranchStateKind {
        match self {
            Self::Absent => BranchStateKind::Absent,
            Self::Live => BranchStateKind::Live,
            Self::Stale(_) => BranchStateKind::Stale,
            Self::Spent => BranchStateKind::Spent,
        }
    }

    /// Whether the branch head may serve as the committed root; a stale one's shape is frozen.
    fn is_live(&self) -> bool {
        matches!(self, Self::Live)
    }

    /// How the ref update behaves: a fast-forward-only repoint of a spent or stale
    /// branch would keep its merged commits or frozen root.
    fn ref_update(&self) -> RefUpdate {
        match self {
            Self::Spent | Self::Stale(_) => RefUpdate::Reset,
            Self::Absent | Self::Live => RefUpdate::FastForward,
        }
    }
}

/// Classify the announce branch.
///
/// Ancestry is asked unconditionally, so an indeterminate compare fails closed
/// on every run. [`BranchComparison::Diverged`] cannot tell squash-merged from
/// unmerged: an open pull request means unmerged ([`BranchState::Stale`]).
async fn resolve_branch_state(
    forge: &dyn Forge,
    index_repo: &RepoCoordinate,
    fork: Option<&RepoCoordinate>,
    branch: &str,
) -> Result<BranchState, AnnounceError> {
    let Some(fork) = fork else {
        return Ok(BranchState::Absent);
    };
    if forge.get_ref_sha(fork, &format!("heads/{branch}")).await?.is_none() {
        return Ok(BranchState::Absent);
    }
    match forge.compare_branch(index_repo, INDEX_BASE_REF, fork, branch).await? {
        // Kept even with no open request; the unchanged path opens the one they never got.
        BranchComparison::Ahead => Ok(BranchState::Live),
        BranchComparison::Identical | BranchComparison::Behind => Ok(BranchState::Spent),
        BranchComparison::Diverged => match forge.find_open_pull_request(index_repo, fork, branch).await? {
            Some(pull_request) => Ok(BranchState::Stale(pull_request)),
            None => Ok(BranchState::Spent),
        },
    }
}

/// Read the committed root from the announce branch head while [`BranchState::Live`], else the index `main`.
///
/// `branch_repo` is the verified coordinate the branch lives in (`None` for
/// `--output` and a fork target with no fork yet). Liveness comes from the caller's
/// `branch_state`, never re-asked, so it agrees with the commit's base.
///
/// # Errors
///
/// [`AnnounceError::MissingBaseRef`] when the index base ref does not resolve,
/// [`AnnounceError::RootParse`] when a stale branch head's root is not JSON, or
/// any forge failure.
async fn read_committed_root(
    forge: &dyn Forge,
    index_repo: &RepoCoordinate,
    branch_repo: Option<&RepoCoordinate>,
    branch_state: &BranchState,
    root_path: &str,
    branch: &str,
) -> Result<RootRead, AnnounceError> {
    if let Some(repo) = branch_repo.filter(|_| branch_state.is_live())
        && let Some(branch_sha) = forge.get_ref_sha(repo, &format!("heads/{branch}")).await?
    {
        let bytes = forge.get_file_contents(repo, root_path, &branch_sha).await?;
        return Ok(RootRead {
            bytes,
            branch_sha: Some(branch_sha.clone()),
            base_sha: branch_sha,
            repo: repo.clone(),
            base_ref: branch.to_string(),
            carried: None,
        });
    }
    let base_sha = forge
        .get_ref_sha(index_repo, &format!("heads/{INDEX_BASE_REF}"))
        .await?
        .ok_or_else(|| AnnounceError::MissingBaseRef {
            repo: index_repo.full_path(),
        })?;
    let bytes = forge.get_file_contents(index_repo, root_path, &base_sha).await?;
    // Only `tags` from a stale branch; every other key of its root may be pre-migration.
    let carried = match (branch_repo, branch_state) {
        (Some(repo), BranchState::Stale(_)) => branch_head_tags(forge, repo, root_path, branch).await?,
        _ => None,
    };
    Ok(RootRead {
        bytes,
        branch_sha: None,
        base_sha,
        repo: index_repo.clone(),
        base_ref: INDEX_BASE_REF.to_string(),
        carried,
    })
}

/// The announce branch head: its root's `tags` object and where its objects can be read.
///
/// `None` when the ref, the file or the key is absent: failing instead would keep
/// the package frozen.
///
/// # Errors
///
/// [`AnnounceError::RootParse`] when the branch head's root is not valid JSON,
/// or any forge failure.
async fn branch_head_tags(
    forge: &dyn Forge,
    repo: &RepoCoordinate,
    root_path: &str,
    branch: &str,
) -> Result<Option<BranchHead>, AnnounceError> {
    let Some(branch_sha) = forge.get_ref_sha(repo, &format!("heads/{branch}")).await? else {
        return Ok(None);
    };
    let Some(bytes) = forge.get_file_contents(repo, root_path, &branch_sha).await? else {
        return Ok(None);
    };
    let root: Value = serde_json::from_slice(&bytes).map_err(|source| AnnounceError::RootParse {
        path: root_path.to_string(),
        source,
    })?;
    Ok(root.get("tags").filter(|tags| tags.is_object()).map(|tags| BranchHead {
        tags: tags.clone(),
        repo: repo.clone(),
        sha: branch_sha,
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::forge::{CapabilityName, CheckStatus, ForgeError, ForgeIdentity, ForkIdentity};

    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
    use ocx_oci::client::{ManifestPresence, NotFoundCode};

    /// A committed root for `acme/widget` on a loopback physical repository,
    /// carrying `tags` verbatim.
    fn committed_root(tags: Value) -> Value {
        serde_json::json!({
            "name": "ocx.sh/acme/widget",
            "repository": "oci://127.0.0.1/x",
            "owners": [{ "github": "alice", "github_id": 1 }],
            "status": "active",
            "created": "2026-07-24",
            "desc": null,
            "tags": tags,
        })
    }

    /// The index repository every fixture announces into.
    fn index_repo() -> RepoCoordinate {
        RepoCoordinate {
            host: None,
            namespace: "ocx-sh".to_string(),
            project: "index".to_string(),
        }
    }

    fn request(curated: TagSelection) -> AnnounceRequest {
        AnnounceRequest {
            package: ocx_oci::PackageRef::new_registry("acme/widget", "ocx.sh"),
            curated,
            target: AnnounceTarget::Out(std::path::PathBuf::from("unused")),
            index_repo: index_repo(),
            yank: Vec::new(),
            unyank: Vec::new(),
            yank_reason: String::new(),
            // The loopback physical host is forbidden by default; trusting it
            // is what lets the observe loop reach the stub transport.
            trusted_hosts: vec!["127.0.0.1".to_string()],
            // No plain-HTTP allowance: the fixture's dial scheme is https, so
            // the guard's route decision does not depend on the ambient
            // environment.
            insecure_hosts: Vec::new(),
            ephemeral: false,
            run_url: None,
        }
    }

    /// Seed the stub with a one-platform image index served at
    /// `127.0.0.1/x:<tag>`, returning the digest it resolves to.
    ///
    /// Pretty-printed for the same reason as `pipeline::tests::seed_manifest`:
    /// the served encoding must differ from serde's canonical one, or a
    /// re-serializing regression stays invisible to every byte assertion.
    ///
    /// The digest is returned because a **C6 no-op needs it**: a committed root
    /// whose tag already records exactly this digest is one that re-observes
    /// byte-identically, which is the only honest way to drive an unchanged run.
    fn seed_index(data: &StubTransportData, tag: &str) -> String {
        let manifest = ocx_oci::Manifest::ImageIndex(ocx_oci::ImageIndex {
            schema_version: ocx_oci::INDEX_SCHEMA_VERSION,
            media_type: Some(ocx_oci::OCI_IMAGE_INDEX_MEDIA_TYPE.to_string()),
            artifact_type: None,
            manifests: vec![ocx_oci::ImageIndexEntry {
                media_type: ocx_oci::OCI_IMAGE_MEDIA_TYPE.to_string(),
                digest: format!("sha256:{}", "a".repeat(64)),
                size: 0,
                platform: Some(ocx_oci::native::Platform {
                    architecture: "amd64".into(),
                    os: "linux".into(),
                    os_version: None,
                    os_features: None,
                    variant: None,
                    features: None,
                }),
                artifact_type: None,
                annotations: None,
            }],
            annotations: None,
        });
        let bytes = serde_json::to_vec_pretty(&manifest).expect("index serializes");
        let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
        data.write()
            .manifests
            .insert(format!("127.0.0.1/x:{tag}"), (bytes, digest.to_string()));
        digest.to_string()
    }

    /// Seed a `__ocx.desc` artifact (readme layer only) at `127.0.0.1/x`, and
    /// return the readme bytes' own hex digest — the CAS name the announce must
    /// write it under.
    fn seed_description(data: &StubTransportData) -> String {
        let readme = b"# widget\n".as_slice();
        let readme_digest = ocx_oci::Algorithm::Sha256.hash(readme);
        data.write().blobs.insert(readme_digest.to_string(), readme.to_vec());
        let manifest = ocx_oci::Manifest::Image(ocx_oci::ImageManifest {
            artifact_type: Some(ocx_oci::media_type::MEDIA_TYPE_DESCRIPTION_V1.to_string()),
            layers: vec![ocx_oci::Descriptor {
                media_type: ocx_oci::media_type::MEDIA_TYPE_MARKDOWN.to_string(),
                digest: readme_digest.to_string(),
                size: i64::try_from(readme.len()).expect("test blob fits i64"),
                urls: None,
                artifact_type: None,
                annotations: None,
            }],
            annotations: Some([(ocx_oci::annotations::TITLE.to_string(), "Widget".to_string())].into()),
            ..Default::default()
        });
        let bytes = serde_json::to_vec_pretty(&manifest).expect("manifest serializes");
        let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
        data.write()
            .manifests
            .insert("127.0.0.1/x:__ocx.desc".to_string(), (bytes, digest.to_string()));
        readme_digest.hex().to_string()
    }

    /// The commit the fixtures' base root is read at. Only the orphan diff's
    /// logo probe reads anything there, and [`FakeForge`] answers by ref, so a
    /// fixture that seeds no root at this sha probes "absent" — which is what
    /// every pass below wants, none of them having a logo.
    const BASE_SHA: &str = "base-sha";

    /// One regeneration pass over `root`, read at [`BASE_SHA`] in the index
    /// repository — the shape every pass fixture wants, with the timestamp and
    /// the package pinned so a row states only what it varies.
    async fn rebuild(
        publisher: &Publisher,
        forge: &FakeForge,
        root: &Value,
        request: &AnnounceRequest,
    ) -> Result<Rebuilt, AnnounceError> {
        observe_and_rebuild(
            publisher,
            forge,
            RootBase {
                root,
                repo: &request.index_repo,
                sha: BASE_SHA,
                carried: None,
                ref_update: RefUpdate::FastForward,
            },
            request,
            "2026-07-25T00:00:00Z",
            ROOT_PATH,
            "acme/widget",
        )
        .await
    }

    /// The `repository` lift moved out of `extract_physical` and into the pass,
    /// and a field lift is exactly the kind of refactor that drops the refusal
    /// it used to carry: a root with no pointer names no registry, so it must
    /// still fail rather than resolve one from somewhere else.
    ///
    /// No registry is seeded and none is reached — the refusal is ahead of the
    /// SSRF pre-flight, which is ahead of every request.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_root_without_a_repository_pointer_is_still_refused() {
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            StubTransportData::new(),
        ))));
        let root = serde_json::json!({ "name": "ocx.sh/acme/widget", "tags": {} });

        let Err(error) = rebuild(
            &publisher,
            &FakeForge::new(),
            &root,
            &request(TagSelection::Replace(vec!["1.0.0".to_string()])),
        )
        .await
        else {
            panic!("a root carrying no repository pointer must be refused, not regenerated");
        };

        assert!(
            matches!(error, AnnounceError::RootMissingField { field: "repository" }),
            "the refusal names the absent field, got {error:?}"
        );
    }

    /// A moved description is written back into the root's EXISTING `desc` slot,
    /// not appended: the index CI re-serializes the committed root and rejects
    /// any byte that differs, so a `desc` landing after `tags` fails the PR.
    /// Its readme rides along in the same atomic file set (C15).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_moved_description_rewrites_desc_in_place_and_carries_its_readme() {
        let data = StubTransportData::new();
        seed_index(&data, "1.0.0");
        let readme_hex = seed_description(&data);
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(data))));
        let root = committed_root(serde_json::json!({}));

        let rebuilt = rebuild(
            &publisher,
            &FakeForge::new(),
            &root,
            &request(TagSelection::Replace(vec!["1.0.0".to_string()])),
        )
        .await
        .expect("the description observes alongside the tag");

        assert!(rebuilt.desc_updated, "the description moved from null to an object");
        let announced: Value = serde_json::from_slice(&rebuilt.root_bytes).expect("the root is JSON");
        let fields: Vec<&str> = announced
            .as_object()
            .expect("the root is an object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            fields,
            vec!["name", "repository", "owners", "status", "created", "desc", "tags"],
            "desc keeps its committed position — CONTRACTS field order is a wire contract"
        );
        assert!(announced["desc"]["digest"].is_string(), "desc is no longer null");
        assert!(
            rebuilt
                .files
                .contains_key(&format!("p/acme/widget/o/sha256/{readme_hex}.md")),
            "the readme blob ships in the same commit as the root: {:?}",
            rebuilt.files.keys().collect::<Vec<_>>()
        );
    }

    /// The D7 drop list is threaded out of the regeneration pass, not recomputed
    /// or dropped on the floor: every `AnnounceOutcome` construction site reads
    /// it from here, and the retry pass supersedes it from the same field.
    #[tokio::test(flavor = "multi_thread")]
    async fn regeneration_threads_the_reserved_drops_out_of_the_pass() {
        let data = StubTransportData::new();
        seed_index(&data, "1.0.0");
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(data))));
        let keep = format!("__ocx.keep.sha256-{}", "a".repeat(64));
        let root = committed_root(serde_json::json!({}));
        let request = request(TagSelection::Replace(vec![
            "1.0.0".to_string(),
            "__ocx.desc".to_string(),
            keep.clone(),
        ]));

        let rebuilt = rebuild(&publisher, &FakeForge::new(), &root, &request)
            .await
            .expect("the one real version announces");

        assert_eq!(
            rebuilt.reserved_dropped,
            vec!["__ocx.desc".to_string(), keep],
            "both reserved tags ride out of the pass"
        );
        assert_eq!(rebuilt.observed.len(), 1, "only the real version was observed");
        assert_eq!(rebuilt.observed[0].tag, "1.0.0");
    }

    /// A reserved tag never reaches the registry: it is dropped at resolution,
    /// so no round trip is spent on a tag that cannot be a version.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_reserved_tag_costs_no_registry_round_trip() {
        let data = StubTransportData::new();
        seed_index(&data, "1.0.0");
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));
        let root = committed_root(serde_json::json!({}));
        let request = request(TagSelection::Replace(vec![
            "1.0.0".to_string(),
            "__ocx.desc".to_string(),
        ]));

        rebuild(&publisher, &FakeForge::new(), &root, &request)
            .await
            .expect("the one real version announces");

        let manifest_pulls = data.read().calls.iter().filter(|c| *c == "pull_manifest_raw").count();
        assert_eq!(
            manifest_pulls,
            1,
            "exactly one tag was fetched: {:?}",
            data.read().calls
        );
    }

    // ── --tags-from-registry ─────────────────────────────────────────────────

    /// The registry supplies the candidates: a tag the physical repository
    /// serves but the committed root has never carried gets announced.
    #[tokio::test(flavor = "multi_thread")]
    async fn from_registry_discovers_a_tag_the_committed_root_lacks() {
        let data = StubTransportData::new();
        seed_index(&data, "1.0.0");
        seed_index(&data, "2.0.0");
        data.write().tags = vec![vec!["1.0.0".to_string(), "2.0.0".to_string()]];
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(data))));
        let root = committed_root(serde_json::json!({
            "1.0.0": { "content": format!("sha256:{}", "b".repeat(64)), "observed": "2026-07-01T00:00:00Z" }
        }));

        let rebuilt = rebuild(
            &publisher,
            &FakeForge::new(),
            &root,
            &request(TagSelection::FromRegistry),
        )
        .await
        .expect("both registry tags announce");

        let observed: Vec<&str> = rebuilt.observed.iter().map(|entry| entry.tag.as_str()).collect();
        assert_eq!(
            observed,
            vec!["1.0.0", "2.0.0"],
            "the committed tag first, then the one only the registry knew"
        );
    }

    /// X3 ordering, and the reason the pre-flight had to move: under
    /// `--tags-from-registry` the **tag listing** is the first registry request,
    /// so a pre-flight left inside the observe loop would have guarded nothing.
    /// A forbidden host must therefore cost zero registry calls of any kind —
    /// not merely zero observes. The `__ocx.desc` probe is the third kind of
    /// request in the pass and is seeded here so a mis-ordered one would show up
    /// as a recorded call rather than a silent absence.
    #[tokio::test(flavor = "multi_thread")]
    async fn from_registry_refuses_a_forbidden_host_before_listing_any_tag() {
        let data = StubTransportData::new();
        data.write().tags = vec![vec!["1.0.0".to_string()]];
        seed_description(&data);
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));
        let root = committed_root(serde_json::json!({}));
        // The default `request` trusts loopback; this one does not, so the
        // committed root's `oci://127.0.0.1/x` pointer is forbidden.
        let mut request = request(TagSelection::FromRegistry);
        request.trusted_hosts = Vec::new();

        let result = rebuild(&publisher, &FakeForge::new(), &root, &request).await;

        assert!(
            matches!(result, Err(AnnounceError::Ssrf { .. })),
            "a forbidden physical host must be refused"
        );
        let inner = data.read();
        assert!(
            inner.calls.is_empty(),
            "no registry call — listing included — may precede the SSRF refusal: {:?}",
            inner.calls
        );
        assert!(inner.auth_calls.is_empty(), "no auth call may precede the SSRF refusal");
    }

    // ── A scripted forge ─────────────────────────────────────────────────────

    /// The announce branch every fixture below writes to, and the two refs the
    /// orchestration resolves.
    const BRANCH: &str = "indexbot-announce-acme-widget";
    const BRANCH_REF: &str = "heads/indexbot-announce-acme-widget";
    const MAIN_REF: &str = "heads/main";

    /// The one root path every fixture announces — the path [`FakeForge`]
    /// answers out of its `roots` map, so a read of anything else is a read of
    /// a CAS object and is answered from `files`.
    const ROOT_PATH: &str = "p/acme/widget.json";

    /// A scripted [`Forge`] that records every call.
    ///
    /// The workspace's only two `impl Forge` are REST clients, and
    /// [`announce`] takes `&dyn Forge`, so nothing here could drive the
    /// orchestration end to end without this. It **counts** calls as well as
    /// answering them because most of what has to be proved is *how many times*
    /// a method ran: [`ForgeError::NonFastForward`] and
    /// [`ForgeError::StaleLease`] classify to the same exit code, so a retry
    /// that silently never fires for one of them is invisible to any assertion
    /// on the outcome alone.
    ///
    /// The methods announce must never reach panic instead of answering, which
    /// makes their absence an assertion rather than a silence.
    struct FakeForge {
        /// `<ref>` → the shas successive [`Forge::get_ref_sha`] calls answer
        /// with, the last entry repeating. A two-entry ref is how "the base
        /// moved between the first read and the retry's re-read" is expressed;
        /// an absent key is a ref that does not exist.
        refs: HashMap<String, Vec<Option<String>>>,
        /// Commit sha → the root bytes [`Forge::get_file_contents`] serves at
        /// it. An absent sha is an absent file, which is what an unclaimed
        /// namespace looks like from here.
        roots: HashMap<String, Vec<u8>>,
        /// `(commit sha, path)` → the bytes served there, for every path that
        /// is not the root. Keyed by path as well as ref because the orphan
        /// diff's logo probe asks for one exact object and takes the answer as
        /// "this extension is the one on disk": a fixture that served the root
        /// at every path would report both `.png` and `.svg` present.
        files: HashMap<(String, String), Vec<u8>>,
        /// Every read of a non-root path fails — the transport fault the orphan
        /// probe must propagate rather than read as "no such object".
        failing_reads: bool,
        /// Every read of a non-root path yields once while counted in flight, so concurrent
        /// probes overlap and [`FakeForge::max_reads_in_flight`] can see them.
        yielding_reads: bool,
        comparison: BranchComparison,
        open_request: Option<PullRequest>,
        mergeability: Mergeability,
        fork: Option<ForkIdentity>,
        /// What [`Forge::authenticated_identity`] answers; `None` is a credential with no account.
        identity: Option<ForgeIdentity>,
        /// [`Forge::authenticated_identity`] fails instead of answering.
        failing_identity: bool,
        /// The account [`Forge::open_or_update_pull_request`] reports as the request's author, on a reused request.
        request_author: Option<String>,
        state: Mutex<FakeState>,
    }

    /// What the double has recorded, and what it has left to answer with.
    #[derive(Default)]
    struct FakeState {
        /// How many times each `<ref>` has been resolved so far.
        ref_reads: HashMap<String, usize>,
        /// Scripted [`Forge::commit_files`] failures, consumed in order. `None`
        /// — and an exhausted queue — means the call succeeds.
        commit_failures: VecDeque<Option<ForgeError>>,
        /// The same for [`Forge::open_or_update_pull_request`].
        open_failures: VecDeque<Option<ForgeError>>,
        /// One entry per `commit_files` call: the atomic file set it carried and
        /// the ref update it asked for.
        commits: Vec<(BTreeMap<String, FileChange>, RefUpdate)>,
        opens: usize,
        push_access_probes: usize,
        mergeability_reads: usize,
        /// The message of each `commit_files` call, in call order.
        messages: Vec<String>,
        /// The body of each `open_or_update_pull_request` call, in call order.
        request_bodies: Vec<String>,
        /// Every non-root path [`Forge::get_file_contents`] was asked for, in call order.
        object_reads: Vec<String>,
        reads_in_flight: usize,
        max_reads_in_flight: usize,
    }

    impl FakeForge {
        /// A forge that knows no ref and no root: every read answers "absent".
        fn new() -> Self {
            Self {
                refs: HashMap::new(),
                roots: HashMap::new(),
                files: HashMap::new(),
                failing_reads: false,
                yielding_reads: false,
                comparison: BranchComparison::Ahead,
                open_request: None,
                mergeability: Mergeability::Mergeable,
                fork: None,
                identity: None,
                failing_identity: false,
                request_author: None,
                state: Mutex::new(FakeState::default()),
            }
        }

        /// `r#ref` resolves to `shas` in call order; the last entry repeats.
        fn with_ref(mut self, r#ref: &str, shas: &[Option<&str>]) -> Self {
            self.refs.insert(
                r#ref.to_string(),
                shas.iter().map(|sha| sha.map(ToString::to_string)).collect(),
            );
            self
        }

        /// The canonical bytes of `root` are served at commit `sha` — canonical
        /// because that is what a committed root is, and the C6 byte comparison
        /// reads it directly.
        fn with_root(mut self, sha: &str, root: &Value) -> Self {
            self.roots.insert(sha.to_string(), serialize_root(root));
            self
        }

        /// `path` exists at commit `sha` — the fixture for an object the orphan
        /// probe can find.
        fn with_file(mut self, sha: &str, path: &str, bytes: &[u8]) -> Self {
            self.files.insert((sha.to_string(), path.to_string()), bytes.to_vec());
            self
        }

        /// The CAS object for `digest` exists at commit `sha`, where the committed root names it.
        fn with_cas_object(self, sha: &str, digest: &str) -> Self {
            let hex = digest.strip_prefix("sha256:").expect("a sha256 digest");
            self.with_file(sha, &format!("p/acme/widget/o/sha256/{hex}.json"), b"{}")
        }

        /// Every object read fails with a server error.
        fn failing_reads(mut self) -> Self {
            self.failing_reads = true;
            self
        }

        /// Object reads yield once mid-flight, so overlapping probes are observable.
        fn yielding_reads(mut self) -> Self {
            self.yielding_reads = true;
            self
        }

        /// The most object reads that were in flight at once.
        fn max_reads_in_flight(&self) -> usize {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .max_reads_in_flight
        }

        /// A diverged branch under an open request — [`BranchState::Stale`].
        fn stale_with(mut self, pull_request: PullRequest) -> Self {
            self.comparison = BranchComparison::Diverged;
            self.open_request = Some(pull_request);
            self
        }

        fn with_mergeability(mut self, mergeability: Mergeability) -> Self {
            self.mergeability = mergeability;
            self
        }

        fn with_identity(mut self, login: &str) -> Self {
            self.identity = Some(ForgeIdentity {
                login: login.to_string(),
                id: 1,
                bot: false,
            });
            self
        }

        fn failing_identity(mut self) -> Self {
            self.failing_identity = true;
            self
        }

        /// Opening the request reuses one that `login` opened.
        fn with_request_author(mut self, login: &str) -> Self {
            self.request_author = Some(login.to_string());
            self
        }

        fn with_fork(mut self, fork: ForkIdentity) -> Self {
            self.fork = Some(fork);
            self
        }

        fn failing_commits(mut self, failures: Vec<Option<ForgeError>>) -> Self {
            self.state
                .get_mut()
                .expect("the fixture lock is uncontended")
                .commit_failures = failures.into();
            self
        }

        fn failing_opens(mut self, failures: Vec<Option<ForgeError>>) -> Self {
            self.state
                .get_mut()
                .expect("the fixture lock is uncontended")
                .open_failures = failures.into();
            self
        }

        /// One entry per `commit_files` call, in call order.
        fn commits(&self) -> Vec<(BTreeMap<String, FileChange>, RefUpdate)> {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .commits
                .clone()
        }

        fn opens(&self) -> usize {
            self.state.lock().expect("the fixture lock is uncontended").opens
        }

        fn commit_messages(&self) -> Vec<String> {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .messages
                .clone()
        }

        fn request_bodies(&self) -> Vec<String> {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .request_bodies
                .clone()
        }

        fn object_reads(&self) -> Vec<String> {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .object_reads
                .clone()
        }

        fn push_access_probes(&self) -> usize {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .push_access_probes
        }

        fn mergeability_reads(&self) -> usize {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .mergeability_reads
        }
    }

    /// The root bytes one recorded `commit_files` call carried.
    fn committed_root_bytes(commit: &(BTreeMap<String, FileChange>, RefUpdate)) -> String {
        let FileChange::Put(bytes) = commit
            .0
            .get("p/acme/widget.json")
            .expect("every commit carries the root")
        else {
            panic!("the root is written, never deleted")
        };
        String::from_utf8(bytes.clone()).expect("the root is UTF-8")
    }

    #[async_trait::async_trait]
    impl Forge for FakeForge {
        async fn authenticated_identity(&self) -> Result<Option<ForgeIdentity>, ForgeError> {
            if self.failing_identity {
                return Err(ForgeError::Status {
                    url: "user".to_string(),
                    status: 500,
                    detail: "the fixture refuses the identity read".to_string(),
                });
            }
            Ok(self.identity.clone())
        }

        async fn resolve_user(&self, _login: &str) -> Result<Option<ForgeIdentity>, ForgeError> {
            unreachable!("announce resolves no login")
        }

        async fn get_file_contents(
            &self,
            _repo: &RepoCoordinate,
            path: &str,
            r#ref: &str,
        ) -> Result<Option<Vec<u8>>, ForgeError> {
            if path == ROOT_PATH {
                return Ok(self.roots.get(r#ref).cloned());
            }
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .object_reads
                .push(path.to_string());
            if self.failing_reads {
                return Err(ForgeError::Status {
                    url: path.to_string(),
                    status: 500,
                    detail: "the fixture refuses every object read".to_string(),
                });
            }
            if self.yielding_reads {
                {
                    let mut state = self.state.lock().expect("the fixture lock is uncontended");
                    state.reads_in_flight += 1;
                    state.max_reads_in_flight = state.max_reads_in_flight.max(state.reads_in_flight);
                }
                tokio::task::yield_now().await;
                self.state
                    .lock()
                    .expect("the fixture lock is uncontended")
                    .reads_in_flight -= 1;
            }
            Ok(self.files.get(&(r#ref.to_string(), path.to_string())).cloned())
        }

        async fn get_ref_sha(&self, _repo: &RepoCoordinate, r#ref: &str) -> Result<Option<String>, ForgeError> {
            let position = {
                let mut state = self.state.lock().expect("the fixture lock is uncontended");
                let reads = state.ref_reads.entry(r#ref.to_string()).or_default();
                let position = *reads;
                *reads += 1;
                position
            };
            let Some(answers) = self.refs.get(r#ref) else {
                return Ok(None);
            };
            Ok(answers.get(position).or_else(|| answers.last()).cloned().flatten())
        }

        async fn compare_branch(
            &self,
            _repo: &RepoCoordinate,
            _base: &str,
            _head: &RepoCoordinate,
            _head_branch: &str,
        ) -> Result<BranchComparison, ForgeError> {
            Ok(self.comparison)
        }

        async fn find_open_pull_request(
            &self,
            _index: &RepoCoordinate,
            _head: &RepoCoordinate,
            _branch: &str,
        ) -> Result<Option<PullRequest>, ForgeError> {
            Ok(self.open_request.clone())
        }

        async fn pull_request_mergeability(
            &self,
            _index: &RepoCoordinate,
            _number: u64,
        ) -> Result<Mergeability, ForgeError> {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .mergeability_reads += 1;
            Ok(self.mergeability)
        }

        async fn find_fork(
            &self,
            _upstream: &RepoCoordinate,
            _fork: &RepoCoordinate,
        ) -> Result<Option<ForkIdentity>, ForgeError> {
            Ok(self.fork.clone())
        }

        async fn ensure_fork(
            &self,
            _upstream: &RepoCoordinate,
            _target_owner: Option<&str>,
        ) -> Result<ForkIdentity, ForgeError> {
            unreachable!("every fork fixture here resolves an existing fork, so C6 provokes no create")
        }

        async fn sync_fork(&self, _fork: &RepoCoordinate, _branch: &str) {}

        async fn ensure_push_access(&self, _repo: &RepoCoordinate) -> Result<PushAccess, ForgeError> {
            self.state
                .lock()
                .expect("the fixture lock is uncontended")
                .push_access_probes += 1;
            // A row only a real probe can produce, so "the outcome was seeded"
            // and "the outcome was filled in by the preflight" are different
            // observable states rather than the same all-skipped array.
            let mut access = PushAccess::skipped_all();
            access.record(CapabilityName::PushAccess, CheckStatus::Passed, None);
            Ok(access)
        }

        async fn commit_files(
            &self,
            _repo: &RepoCoordinate,
            _branch: &str,
            _base: CommitBase<'_>,
            message: &str,
            files: &BTreeMap<String, FileChange>,
            update: RefUpdate,
        ) -> Result<String, ForgeError> {
            let mut state = self.state.lock().expect("the fixture lock is uncontended");
            state.messages.push(message.to_string());
            state.commits.push((files.clone(), update));
            let sequence = state.commits.len();
            if let Some(Some(failure)) = state.commit_failures.pop_front() {
                return Err(failure);
            }
            Ok(format!("commit-{sequence}"))
        }

        async fn open_or_update_pull_request(
            &self,
            _index: &RepoCoordinate,
            _head: &RepoCoordinate,
            _branch: &str,
            _base: &str,
            _title: &str,
            body: &str,
        ) -> Result<PullRequest, ForgeError> {
            let mut state = self.state.lock().expect("the fixture lock is uncontended");
            state.opens += 1;
            state.request_bodies.push(body.to_string());
            if let Some(Some(failure)) = state.open_failures.pop_front() {
                return Err(failure);
            }
            Ok(PullRequest {
                number: 7,
                html_url: "https://example.invalid/pull/7".to_string(),
                updated: self.request_author.is_some(),
                author: self.request_author.clone(),
            })
        }
    }

    // ── orphan_paths: the index drops what the new root stopped naming ───────

    /// A 64-hex digest string, told apart by its fill character.
    fn digest(fill: char) -> String {
        format!("sha256:{}", fill.to_string().repeat(64))
    }

    /// The CAS path `digest` lands at under this package.
    fn object(digest: &str, extension: &str) -> String {
        let hex = digest.trim_start_matches("sha256:");
        format!("p/acme/widget/o/sha256/{hex}.{extension}")
    }

    /// A root referencing `tags` by content digest, plus an optional
    /// description — the two halves of a root's referenced set.
    fn referencing(tags: &[String], description: Value) -> Value {
        let tags: serde_json::Map<String, Value> = tags
            .iter()
            .enumerate()
            .map(|(index, content)| (format!("{index}.0.0"), serde_json::json!({ "content": content })))
            .collect();
        serde_json::json!({ "tags": tags, "desc": description })
    }

    /// The orphan set between two roots, read at [`BASE_SHA`] in the index.
    async fn orphans(
        forge: &FakeForge,
        previous: Option<&Value>,
        new_root: &Value,
    ) -> Result<Vec<String>, AnnounceError> {
        pipeline::orphan_paths(previous, new_root, "acme/widget", forge, &index_repo(), BASE_SHA).await
    }

    /// The mandate's core case: a digest moved, so the object nobody reaches
    /// any more leaves the index in the same commit that stops reaching it —
    /// and the tag that did not move keeps its object, which is what says the
    /// diff is a diff and not a sweep of everything the previous root held.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_moved_tag_orphans_its_old_object_and_spares_the_unmoved_one() {
        let previous = referencing(&[digest('a'), digest('b')], Value::Null);
        let new_root = referencing(&[digest('c'), digest('b')], Value::Null);

        let paths = orphans(&FakeForge::new(), Some(&previous), &new_root)
            .await
            .expect("a tag's extension is known, so nothing is probed");

        assert_eq!(
            paths,
            vec![object(&digest('a'), "json")],
            "only the abandoned digest's object is dropped"
        );
    }

    /// A description edit moves the readme's own digest, and the markdown blob
    /// the old one named is as unreachable as an abandoned dispatch object.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_changed_readme_orphans_the_markdown_blob() {
        let previous = referencing(&[], serde_json::json!({ "readme": digest('a') }));
        let new_root = referencing(&[], serde_json::json!({ "readme": digest('b') }));

        let paths = orphans(&FakeForge::new(), Some(&previous), &new_root)
            .await
            .expect("a readme's extension is known too");

        assert_eq!(paths, vec![object(&digest('a'), "md")]);
    }

    /// The logo is the one reference whose extension the root does not record,
    /// so the old object is found by probing `.png` then `.svg`. A publisher
    /// who replaces a PNG logo with an SVG leaves the PNG behind, and this is
    /// the read that finds it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_logo_that_changed_format_is_found_by_probing_the_parent_commit() {
        let previous = referencing(&[], serde_json::json!({ "readme": digest('a'), "logo": digest('c') }));
        let new_root = referencing(&[], serde_json::json!({ "readme": digest('a'), "logo": digest('d') }));
        let forge = FakeForge::new().with_file(BASE_SHA, &object(&digest('c'), "png"), b"\x89PNG");

        let paths = orphans(&forge, Some(&previous), &new_root)
            .await
            .expect("the probe answers from the parent commit");

        assert_eq!(
            paths,
            vec![object(&digest('c'), "png")],
            "the extension comes from the tree, not from a guess"
        );
    }

    /// Neither extension answering means the object was never committed —
    /// nothing to delete, and a `Delete` naming it would be noise in every
    /// commit. The readme beside it still goes, so this row is not passing
    /// because the whole diff was empty.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_logo_no_commit_ever_wrote_is_skipped() {
        let previous = referencing(&[], serde_json::json!({ "readme": digest('a'), "logo": digest('c') }));
        let new_root = referencing(&[], Value::Null);

        let paths = orphans(&FakeForge::new(), Some(&previous), &new_root)
            .await
            .expect("an absent object is not an error");

        assert_eq!(paths, vec![object(&digest('a'), "md")], "only the readme is nameable");
    }

    /// A failed probe is not an absent object. Reading the failure as "no logo
    /// here" would leave the orphan behind and report a clean sweep, so the run
    /// stops and says the read failed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_logo_probe_propagates_rather_than_skipping() {
        let previous = referencing(&[], serde_json::json!({ "readme": digest('a'), "logo": digest('c') }));
        let new_root = referencing(&[], Value::Null);

        let result = orphans(&FakeForge::new().failing_reads(), Some(&previous), &new_root).await;

        assert!(
            matches!(result, Err(AnnounceError::Forge(_))),
            "the transport failure reaches the caller, got {result:?}"
        );
    }

    /// A fresh claim has no previous root, so there is nothing to diff against
    /// and no reason to spend a round trip. The forge refuses every read here:
    /// the `Ok` is only reachable if no probe was made.
    #[tokio::test(flavor = "multi_thread")]
    async fn no_previous_root_orphans_nothing_without_probing() {
        let new_root = referencing(&[], serde_json::json!({ "readme": digest('a'), "logo": digest('c') }));

        let paths = orphans(&FakeForge::new().failing_reads(), None, &new_root)
            .await
            .expect("no probe is made, so the refusing forge is never asked");

        assert!(
            paths.is_empty(),
            "nothing was referenced before, so nothing is orphaned"
        );
    }

    /// A root document is remote data, and its digest strings become path
    /// components. Anything that is not a well-formed `<algorithm>:<hex>` is
    /// dropped before it can be joined into one — a traversal in a `content`
    /// field names no file this run may delete.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_malformed_digest_never_becomes_a_path() {
        let previous = serde_json::json!({
            "tags": {
                "1.0.0": { "content": "../../../p/other/widget.json" },
                "2.0.0": { "content": "sha256:../x" },
            },
            "desc": { "readme": "not-a-digest-at-all", "logo": "sha256:zz" },
        });
        let new_root = referencing(&[], Value::Null);

        let paths = orphans(&FakeForge::new().failing_reads(), Some(&previous), &new_root)
            .await
            .expect("a malformed logo reference is dropped before it can be probed");

        assert!(paths.is_empty(), "no unparseable reference produced a path: {paths:?}");
    }

    /// The default [`request`] with a different write target.
    fn request_to(curated: TagSelection, target: AnnounceTarget) -> AnnounceRequest {
        AnnounceRequest {
            target,
            ..request(curated)
        }
    }

    /// Serve `tags` as one-platform image indices on the loopback physical
    /// repository, and return the digest they all resolve to.
    ///
    /// One digest for every tag is not a simplification: [`seed_index`] builds
    /// the same manifest whatever the tag, so the fixture genuinely serves one
    /// blob under several names.
    fn seed_tags(tags: &[&str]) -> (StubTransportData, String) {
        let data = StubTransportData::new();
        let mut digest = String::new();
        for tag in tags {
            digest = seed_index(&data, tag);
        }
        (data, digest)
    }

    /// A committed root that records `tag` at `digest` — what the registry
    /// currently serves, so re-observing it moves no byte and the run is a C6
    /// no-op.
    fn unchanged_root(tag: &str, digest: &str) -> Value {
        committed_root(serde_json::json!({
            tag: { "content": digest, "observed": "2026-07-01T00:00:00Z" }
        }))
    }

    /// Drive [`announce`] against `forge` and a seeded registry.
    async fn run_announce(
        forge: &FakeForge,
        curated: TagSelection,
        target: AnnounceTarget,
        registry: StubTransportData,
    ) -> Result<AnnounceOutcome, AnnounceError> {
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(registry))));
        announce(&publisher, Some(forge as &dyn Forge), request_to(curated, target)).await
    }

    /// The whole declared capability set, in declaration order, with
    /// `push-access` reading `expected` on this path.
    ///
    /// Asserting the names rather than merely `!is_empty()` is deliberate: a
    /// truncated or reordered array is still non-empty, and the order is what a
    /// report consumer indexes into.
    fn assert_capability_rows(outcome: &AnnounceOutcome, expected: CheckStatus, path: &str) {
        let names: Vec<CapabilityName> = outcome
            .capability_checks
            .checks()
            .iter()
            .map(|check| check.name)
            .collect();
        assert_eq!(
            names,
            CapabilityName::ALL.to_vec(),
            "{path}: the rows are the declared set, in declaration order"
        );
        assert_eq!(
            outcome.capability_checks.status(CapabilityName::PushAccess),
            expected,
            "{path}: the push-access row"
        );
    }

    /// A base root whose one committed tag records a digest the registry no
    /// longer serves, so re-observing it moves the bytes and the run is not a
    /// C6 no-op.
    fn root_with_a_moved_tag() -> Value {
        committed_root(serde_json::json!({
            "0.9.0": { "content": format!("sha256:{}", "b".repeat(64)), "observed": "2026-07-01T00:00:00Z" }
        }))
    }

    fn pull_request_by(number: u64, author: &str) -> PullRequest {
        PullRequest {
            author: Some(author.to_string()),
            ..pull_request(number)
        }
    }

    /// Collects the level and message of every WARN and DEBUG event emitted while it is the default subscriber.
    #[derive(Clone, Default)]
    struct EventRecorder(Arc<Mutex<Vec<(tracing::Level, String)>>>);

    impl EventRecorder {
        fn messages_at(&self, level: tracing::Level) -> Vec<String> {
            self.0
                .lock()
                .expect("the recorder lock is uncontended")
                .iter()
                .filter(|(seen, _)| *seen == level)
                .map(|(_, message)| message.clone())
                .collect()
        }
    }

    struct MessageVisitor(String);

    impl tracing::field::Visit for MessageVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0 = format!("{value:?}");
            }
        }
    }

    impl tracing::Subscriber for EventRecorder {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let level = *event.metadata().level();
            if level == tracing::Level::WARN || level == tracing::Level::DEBUG {
                let mut message = MessageVisitor(String::new());
                event.record(&mut message);
                self.0
                    .lock()
                    .expect("the recorder lock is uncontended")
                    .push((level, message.0));
            }
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// Drives a direct announce of `curated` against `forge` with a recorder installed, returning what it recorded.
    async fn recorded(forge: &FakeForge, curated: TagSelection, registry: StubTransportData) -> EventRecorder {
        let recorder = EventRecorder::default();
        let _default = tracing::subscriber::set_default(recorder.clone());
        run_announce(forge, curated, AnnounceTarget::Direct, registry)
            .await
            .expect("the announce reports");
        recorder
    }

    /// Announces an unchanged tag onto a stale branch whose open request `pull_request` describes,
    /// returning every WARN emitted on the way.
    async fn warnings_reusing(pull_request: PullRequest, identity: Option<&str>) -> Vec<String> {
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let mut forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest))
            .with_cas_object("base", &digest)
            .with_root("branch", &unchanged_root("1.0.0", &digest))
            .with_cas_object("branch", &digest)
            .stale_with(pull_request);
        if let Some(login) = identity {
            forge = forge.with_identity(login);
        }
        recorded(&forge, TagSelection::Refresh, registry)
            .await
            .messages_at(tracing::Level::WARN)
    }

    #[tokio::test]
    async fn reusing_a_request_opened_by_another_account_warns() {
        let warnings = warnings_reusing(pull_request_by(3, "alice"), Some("indexbot")).await;
        assert_eq!(warnings.len(), 1, "one warning for the foreign author: {warnings:?}");
        assert!(warnings[0].contains("another account"), "{warnings:?}");
    }

    #[tokio::test]
    async fn reusing_a_request_opened_by_the_same_account_is_silent() {
        let warnings = warnings_reusing(pull_request_by(3, "indexbot"), Some("indexbot")).await;
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// A GitLab job token has no readable account; warning there would fire on every CI run.
    #[tokio::test]
    async fn reusing_a_request_without_a_known_identity_is_silent() {
        let warnings = warnings_reusing(pull_request_by(3, "alice"), None).await;
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// GitHub and GitLab spell a login with different case in different payloads.
    #[tokio::test]
    async fn reusing_a_request_opened_by_the_same_account_in_another_case_is_silent() {
        let warnings = warnings_reusing(pull_request_by(3, "IndexBot"), Some("indexbot")).await;
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// A failed identity lookup stays silent for the operator but leaves a trace at debug.
    #[tokio::test]
    async fn a_failed_identity_lookup_is_silent_and_traced_at_debug() {
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest))
            .with_cas_object("base", &digest)
            .with_root("branch", &unchanged_root("1.0.0", &digest))
            .with_cas_object("branch", &digest)
            .stale_with(pull_request_by(3, "alice"))
            .failing_identity();

        let recorder = recorded(&forge, TagSelection::Refresh, registry).await;

        assert!(recorder.messages_at(tracing::Level::WARN).is_empty());
        let traces = recorder.messages_at(tracing::Level::DEBUG);
        assert_eq!(traces.len(), 1, "one debug line for the failed lookup: {traces:?}");
        assert!(traces[0].contains("identity"), "{traces:?}");
    }

    /// The unchanged live branch ensures its request, which another account may have opened.
    #[tokio::test]
    async fn an_unchanged_live_branch_warns_when_the_request_is_another_accounts() {
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("branch", &unchanged_root("1.0.0", &digest))
            .with_cas_object("branch", &digest)
            .with_identity("indexbot")
            .with_request_author("alice");

        let warnings = recorded(&forge, TagSelection::Refresh, registry)
            .await
            .messages_at(tracing::Level::WARN);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("another account"), "{warnings:?}");
    }

    /// A run that commits reuses the request through the same open call.
    #[tokio::test]
    async fn a_committing_run_warns_when_the_request_is_another_accounts() {
        let (registry, _) = seed_tags(&["0.9.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &root_with_a_moved_tag())
            .with_identity("indexbot")
            .with_request_author("alice");

        let warnings = recorded(&forge, TagSelection::Refresh, registry)
            .await
            .messages_at(tracing::Level::WARN);

        assert_eq!(forge.commits().len(), 1, "the run committed");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("another account"), "{warnings:?}");
    }

    /// The race retry rebuilds the same stale branch, so a carried tag it drops again must not warn twice.
    #[tokio::test]
    async fn a_dropped_carried_tag_warns_once_across_a_race_retry() {
        let (digest, _, _) = branch_only_object();
        let (registry, _) = seed_tags(&["2.0.0"]);
        probes_answer_manifest_unknown(&registry, 2);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &committed_root(serde_json::json!({})))
            .with_root(
                "branch",
                &committed_root(serde_json::json!({ "0.9.0": durable_row(&digest) })),
            )
            .stale_with(pull_request(5))
            .failing_commits(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        let recorder = recorded(&forge, TagSelection::UnionFile(strings(&["2.0.0"])), registry).await;

        assert_eq!(forge.commits().len(), 2, "the run raced and retried");
        let warnings = recorder.messages_at(tracing::Level::WARN);
        assert_eq!(warnings.len(), 1, "one warning for the one dropped tag: {warnings:?}");
        assert!(warnings[0].contains("dropped a carried tag"), "{warnings:?}");
    }

    fn pull_request(number: u64) -> PullRequest {
        PullRequest {
            number,
            html_url: format!("https://example.invalid/pull/{number}"),
            updated: true,
            author: None,
        }
    }

    fn fork_identity() -> ForkIdentity {
        ForkIdentity {
            full_path: "forkuser/index".to_string(),
            namespace: "forkuser".to_string(),
            project: "index".to_string(),
            id: None,
        }
    }

    fn fork_target() -> AnnounceTarget {
        AnnounceTarget::Fork(RepoCoordinate {
            host: None,
            namespace: "forkuser".to_string(),
            project: "index".to_string(),
        })
    }

    // ── C-055: the two new outcome fields ────────────────────────────────────

    /// Every outcome carries the announce branch and the whole capability array,
    /// on all five construction sites rather than only the committing one.
    ///
    /// Four of the five return before `ensure_push_access` is reached — `--output`,
    /// both unchanged arms, and the whole fork path — so a test driving the
    /// committing path alone stays green while the other four ship an empty
    /// array and an empty branch. `--output` is the one path that reports **no**
    /// branch: it reads none and pushes nothing, and the name is derivable on
    /// every run, so reporting it there would claim a branch was written.
    #[tokio::test(flavor = "multi_thread")]
    async fn announce_outcome_carries_branch_and_capability_checks() {
        // `--output`: writes locally, touches no branch.
        let directory = tempfile::TempDir::new().expect("a scratch directory");
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest))
            .with_cas_object("base", &digest);
        let outcome = run_announce(
            &forge,
            TagSelection::Refresh,
            AnnounceTarget::Out(directory.path().to_path_buf()),
            registry,
        )
        .await
        .expect("--output writes on every run");
        assert!(
            outcome.branch.is_empty(),
            "--output reads no branch and pushes nothing, so it reports none: {:?}",
            outcome.branch
        );
        assert!(!outcome.written_paths.is_empty(), "--output writes the root");
        assert_capability_rows(&outcome, CheckStatus::Skipped, "--output");
        assert_eq!(forge.push_access_probes(), 0, "--output demands no push permission");

        // Unchanged with a stale branch: returns the request the branch already
        // has, without committing.
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest))
            .with_cas_object("base", &digest)
            .with_root("branch", &unchanged_root("1.0.0", &digest))
            .with_cas_object("branch", &digest)
            .stale_with(pull_request(3));
        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("an unchanged stale branch reports its open request");
        assert_eq!(outcome.status, AnnounceStatus::Unchanged);
        assert_eq!(outcome.branch, BRANCH, "the stale-branch arm names the branch");
        assert_capability_rows(&outcome, CheckStatus::Skipped, "unchanged, stale branch");

        // Unchanged with a live branch: ensures the request the branch may be
        // missing, still without committing.
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("branch", &unchanged_root("1.0.0", &digest))
            .with_cas_object("branch", &digest);
        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("an unchanged live branch ensures its request");
        assert_eq!(outcome.branch, BRANCH, "the live-branch arm names the branch");
        assert_capability_rows(&outcome, CheckStatus::Skipped, "unchanged, live branch");

        // Unchanged with nothing unmerged: no request at all.
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest))
            .with_cas_object("base", &digest);
        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("a pure no-op still reports");
        assert!(outcome.pull_request.is_none(), "a pure no-op opens nothing");
        assert_eq!(outcome.branch, BRANCH, "the no-op arm names the branch");
        assert_capability_rows(&outcome, CheckStatus::Skipped, "unchanged, nothing unmerged");

        // The fork-free commit path: the one path that probes push access, so
        // the one path whose row is not `skipped`.
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})));
        let outcome = run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the direct path commits and opens");
        assert_eq!(outcome.status, AnnounceStatus::Updated);
        assert_eq!(outcome.branch, BRANCH, "the committing arm names the branch");
        assert_eq!(forge.push_access_probes(), 1, "the fork-free path probes exactly once");
        assert_capability_rows(&outcome, CheckStatus::Passed, "direct commit");

        // The fork path reaches the same construction site and deliberately does
        // not probe (C6: an unchanged run must demand no permission), so its row
        // is the seeded `skipped` rather than an absent one.
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_fork(fork_identity());
        let outcome = run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            fork_target(),
            registry,
        )
        .await
        .expect("the fork path commits and opens");
        assert!(outcome.fork.is_some(), "the fork path reports its fork");
        assert_eq!(outcome.branch, BRANCH, "the fork arm names the branch");
        assert_eq!(forge.push_access_probes(), 0, "the fork path probes no push access");
        assert_capability_rows(&outcome, CheckStatus::Skipped, "fork commit");
    }

    // ── C-056: the retry wraps the commit-and-open pair ──────────────────────

    /// The rejection is scripted on **`open_or_update_pull_request`**, not on
    /// `commit_files`, and that is the whole point.
    ///
    /// Under the `git` transport `commit_files` performs no network write at
    /// all: the push — and therefore the rejection — happens inside
    /// `open_or_update_pull_request`. With the retry wrapped around the commit
    /// alone, that error escapes and a concurrent announce is silently lost. A
    /// test scripting the rejection on `commit_files` instead passes against the
    /// unwidened code and proves nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn non_fast_forward_retry_wraps_commit_and_open() {
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &committed_root(serde_json::json!({})))
            .failing_opens(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        let outcome = run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the run recovers from a rejection raised by the open call");

        assert!(outcome.pull_request.is_some(), "the retry produced a request");
        assert_eq!(
            forge.commits().len(),
            2,
            "the retry re-ran the commit against the winning head"
        );
        assert_eq!(forge.opens(), 2, "the open call was retried, not abandoned");
    }

    /// A rejection on both attempts must **converge**: exactly one retry, then
    /// the error.
    ///
    /// A fixture that rejects once cannot tell "retried once" from "retries
    /// forever", so the call count is the assertion and the error is only the
    /// corroboration. Turning the one-shot arm into a bounded loop keeps the
    /// error identical and moves the count.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_persistent_race_converges_after_exactly_one_retry() {
        let rejection = || {
            Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })
        };
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &committed_root(serde_json::json!({})))
            .failing_opens(vec![rejection(), rejection()]);

        let result = run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            AnnounceTarget::Direct,
            registry,
        )
        .await;

        assert!(
            matches!(result, Err(AnnounceError::Forge(ForgeError::NonFastForward { .. }))),
            "a still-rejected retry surfaces the race, not a generic failure"
        );
        assert_eq!(forge.opens(), 2, "exactly one retry, never a loop");
        assert_eq!(forge.commits().len(), 2, "exactly one regeneration pass");
    }

    /// The retry regenerates against the head that **won** the race, rather than
    /// re-proposing the pre-race bytes.
    ///
    /// A widened retry that merely re-calls the open request would republish the
    /// content the race already superseded — the loss C-056 exists to prevent,
    /// one layer down. The winner is distinguished by a non-tag field, so the
    /// difference cannot be confused with the curated set being re-resolved.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_retry_regenerates_against_the_winning_head() {
        let (registry, _) = seed_tags(&["1.0.0"]);
        let mut winner = committed_root(serde_json::json!({}));
        winner["created"] = serde_json::json!("2026-08-01");
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &winner)
            .failing_opens(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the retry succeeds");

        let commits = forge.commits();
        assert_eq!(commits.len(), 2, "the retry commits again");
        assert_ne!(
            commits[0].0, commits[1].0,
            "the second commit carries different bytes from the first"
        );
        assert!(
            committed_root_bytes(&commits[1]).contains("2026-08-01"),
            "the second commit is built on the winner's root: {}",
            committed_root_bytes(&commits[1])
        );
    }

    /// A lost `--force-with-lease` drives the same retry as a lost
    /// compare-and-swap.
    ///
    /// `Spent` and `Stale` branches are repointed with [`RefUpdate::Reset`],
    /// which the git transport spells as a leased force-push; losing that race
    /// surfaces as [`ForgeError::StaleLease`], never
    /// [`ForgeError::NonFastForward`]. A predicate naming only the second would
    /// retry under `api` and give up under `git` for the identical race — and
    /// because both variants classify to exit 75, **only the call count can see
    /// the difference**.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stale_lease_drives_the_same_retry_as_a_lost_compare_and_swap() {
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &committed_root(serde_json::json!({})))
            .with_root("branch", &committed_root(serde_json::json!({})))
            .stale_with(pull_request(4))
            .failing_opens(vec![Some(ForgeError::StaleLease {
                branch: BRANCH.to_string(),
            })]);

        let result = run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            AnnounceTarget::Direct,
            registry,
        )
        .await;

        // The count is asserted **before** the result, deliberately: narrowing
        // the predicate back to `NonFastForward` alone leaves one commit and one
        // exit-75 error, and an assertion that reads the outcome first would
        // report the error rather than the missing retry.
        assert_eq!(
            forge.commits().len(),
            2,
            "a lost lease regenerates against the winning head, exactly as a lost compare-and-swap does"
        );
        let outcome = result.expect("a lost lease is a race, and a race is retried");
        assert!(outcome.pull_request.is_some(), "the retry produced a request");
    }

    /// The retry's fallback has nowhere to fall back to, and says so.
    ///
    /// An accumulating retry re-reads the branch; a branch that is genuinely
    /// absent leaves the index base as the only head there is. That arm is
    /// already ridden by every `Absent` retry row in this module — `FakeForge`
    /// arms no `BRANCH_REF` unless a row asks for one, so each of them reaches
    /// the fallback and would red with `MissingBaseRef` if it were deleted.
    /// What none of them reaches is the fallback's own refusal, because they
    /// all arm a base that repeats.
    ///
    /// A base that answers once and then vanishes is the one shape that gets
    /// there: an index whose main was deleted under a racing announce. The
    /// refusal has to be that error and not a panic or a silent absent-root,
    /// because the retry would otherwise commit against no base at all.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_retry_whose_base_ref_vanished_names_the_missing_ref() {
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base"), None])
            .with_root("base", &committed_root(serde_json::json!({})))
            .failing_opens(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        let result = run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            AnnounceTarget::Direct,
            registry,
        )
        .await;

        assert!(
            matches!(result, Err(AnnounceError::MissingBaseRef { .. })),
            "a vanished base is named, never guessed at: {result:?}"
        );
        assert_eq!(
            forge.commits().len(),
            1,
            "and nothing is committed against a base the run could not read"
        );
    }

    /// A failure that is **not** a race must not retry.
    ///
    /// [`ForgeError::MergeRequestUnconfirmed`] means the push already succeeded
    /// and the server was slower than the poll, so retrying pushes a second
    /// time. Widening the arm to `Err(_)` once two calls feed one `match` is the
    /// natural mistake, and the exit code cannot catch it: 75 is shared with
    /// both race variants.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_non_race_failure_never_retries() {
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &committed_root(serde_json::json!({})))
            .failing_opens(vec![Some(ForgeError::MergeRequestUnconfirmed { deadline_secs: 30 })]);

        let result = run_announce(
            &forge,
            TagSelection::Replace(vec!["1.0.0".to_string()]),
            AnnounceTarget::Direct,
            registry,
        )
        .await;

        assert!(
            matches!(
                result,
                Err(AnnounceError::Forge(ForgeError::MergeRequestUnconfirmed { .. }))
            ),
            "an unconfirmed merge request surfaces as itself"
        );
        assert_eq!(forge.commits().len(), 1, "a settled push is never pushed again");
        assert_eq!(forge.opens(), 1, "and the request is never re-opened");
    }

    /// When the regenerated bytes equal the winning head, the commit is skipped
    /// — and the request must still be opened.
    ///
    /// Two identical racing announces both regenerate the same bytes, so a
    /// second commit would push an empty diff (X7). That arm already has an
    /// early-exit shape, which makes it the one place the widening can silently
    /// drop the open call and strand the winner's commit with no request.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_byte_identical_retry_still_opens_the_pull_request() {
        let (registry, digest) = seed_tags(&["0.9.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &root_with_a_moved_tag())
            .with_root("moved", &unchanged_root("0.9.0", &digest))
            .with_cas_object("moved", &digest)
            .failing_opens(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("the byte-identical retry still reports a request");

        assert_eq!(
            outcome.status,
            AnnounceStatus::Unchanged,
            "re-applying C6 against the winner reports unchanged"
        );
        assert_eq!(forge.commits().len(), 1, "no empty-diff commit is pushed");
        assert!(
            outcome.pull_request.is_some(),
            "the winning commit is never stranded without a request"
        );
        assert_eq!(forge.opens(), 2, "the open call still runs after the skipped commit");
    }

    /// The D2 tripwire survives the widening: an unmergeable open request is
    /// refused from the **retry**'s byte-identical arm too, not only from the
    /// first pass.
    ///
    /// That arm commits nothing, so a conflicting request stays conflicting and
    /// would otherwise be reported as a benign `unchanged` — ocx-sh/ocx#399 in
    /// the retry path.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_conflicting_request_is_refused_from_the_retry_arm() {
        let (registry, digest) = seed_tags(&["0.9.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &root_with_a_moved_tag())
            .with_root("moved", &unchanged_root("0.9.0", &digest))
            .with_cas_object("moved", &digest)
            .with_root("branch", &committed_root(serde_json::json!({})))
            .stale_with(pull_request(5))
            .with_mergeability(Mergeability::Conflicting)
            .failing_opens(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        let result = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry).await;

        assert!(
            matches!(result, Err(AnnounceError::PullRequestUnmergeable { .. })),
            "a conflicting request on a write-nothing retry is refused, never reported as unchanged"
        );
        assert_eq!(forge.mergeability_reads(), 1, "the tripwire ran on the retry path");
        assert_eq!(forge.commits().len(), 1, "the retry committed nothing");
    }

    /// S-025: the retry carries the stale branch's tag delta forward and keeps
    /// repointing the ref with [`RefUpdate::Reset`].
    ///
    /// The retry is the arm the widening rewrites, and its carry is the one a
    /// restructure loses: without it the re-read base has no tags at all, the
    /// regenerated root equals the winning head, and the second commit is
    /// skipped — so the tag already announced into the open request disappears.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_retry_carries_the_stale_branch_tags_and_resets_the_ref() {
        // The registry no longer serves the carried tag, so its row and object ride through unobserved.
        let (digest, path, bytes) = branch_only_object();
        let registry = StubTransportData::new();
        probes_answer_manifest_unknown(&registry, 2);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &committed_root(serde_json::json!({})))
            .with_root(
                "branch",
                &committed_root(serde_json::json!({ "0.9.0": durable_row(&digest) })),
            )
            .with_file("branch", &path, &bytes)
            .stale_with(pull_request(6))
            .failing_commits(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("the rebuild retries and lands");

        assert_eq!(
            outcome.base_sha.as_deref(),
            Some("moved"),
            "the report names the base the retry committed on"
        );
        assert_eq!(outcome.carried, strings(&["0.9.0"]));
        let messages = forge.commit_messages();
        assert_eq!(messages.len(), 2, "both attempts committed");
        for text in [
            &messages[1],
            forge.request_bodies().last().expect("a request body was sent"),
        ] {
            assert!(text.contains("\nCarried: 0.9.0\n"), "the retry names the carry: {text}");
            assert!(
                text.contains("\nRebuilt on moved, replacing the branch head\n"),
                "{text}"
            );
        }
        let commits = forge.commits();
        assert_eq!(commits.len(), 2, "the retry committed the carried delta");
        assert!(
            committed_root_bytes(&commits[1]).contains("0.9.0"),
            "the branch's tag survives the retry: {}",
            committed_root_bytes(&commits[1])
        );
        assert_eq!(
            put_at(&commits[1], &path),
            Some(bytes.as_slice()),
            "the carried row keeps its object through the retry"
        );
        assert_eq!(
            commits[1].1,
            RefUpdate::Reset,
            "a rebuilt branch is still repointed, not fast-forwarded"
        );
    }

    /// A row only the stale branch carries, and the object it names as the branch holds it:
    /// `(digest, object path, bytes)`. The digest is the real SHA-256 of the bytes.
    fn branch_only_object() -> (String, String, Vec<u8>) {
        let bytes =
            br#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[]}"#.to_vec();
        let digest = ocx_oci::Algorithm::Sha256.hash(&bytes).to_string();
        let path = object(&digest, "json");
        (digest, path, bytes)
    }

    /// The bytes `commit` writes at `path`, or `None` when it writes none there.
    fn put_at<'a>(commit: &'a (BTreeMap<String, FileChange>, RefUpdate), path: &str) -> Option<&'a [u8]> {
        match commit.0.get(path) {
            Some(FileChange::Put(bytes)) => Some(bytes.as_slice()),
            Some(FileChange::Delete) | None => None,
        }
    }

    /// A stale branch whose root carries one row the base lacks, with that row's object on the
    /// branch head. Rebuilding on the base must commit the object beside the row, or the index
    /// holds a root naming an object that exists nowhere.
    fn stale_forge_carrying(digest: &str, object_path: &str, bytes: &[u8]) -> FakeForge {
        FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root(
                "branch",
                &committed_root(serde_json::json!({ "1.1.0": durable_row(digest) })),
            )
            .with_file("branch", object_path, bytes)
            .stale_with(pull_request(5))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stale_tags_file_rebuild_commits_every_carried_object() {
        let (digest, path, bytes) = branch_only_object();
        let (registry, listed) = seed_tags(&["2.0.0"]);
        let forge = stale_forge_carrying(&digest, &path, &bytes);

        run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["2.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the stale rebuild lands");

        let commits = forge.commits();
        assert_eq!(commits.len(), 1);
        assert!(
            committed_root_bytes(&commits[0]).contains("1.1.0"),
            "the carried row rides the rebuild"
        );
        assert_eq!(
            put_at(&commits[0], &path),
            Some(bytes.as_slice()),
            "the carried row's object is committed with it"
        );
        assert!(
            put_at(&commits[0], &object(&listed, "json")).is_some(),
            "the listed tag's object is committed too"
        );
    }

    /// A reviewer reads the request body to know what merging does: a rebuild that
    /// carries a branch-only tag and repoints the branch must say both.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stale_rebuild_names_the_carried_tag_and_the_reset_in_the_body() {
        let (digest, path, bytes) = branch_only_object();
        let (registry, _) = seed_tags(&["2.0.0"]);
        let forge = stale_forge_carrying(&digest, &path, &bytes);

        let outcome = run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["2.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the stale rebuild lands");

        assert_eq!(outcome.branch_state, Some(BranchStateKind::Stale));
        assert_eq!(outcome.base_sha.as_deref(), Some("base"));
        assert_eq!(outcome.ref_update, Some(RefUpdate::Reset));
        assert_eq!(outcome.carried, strings(&["1.1.0"]));

        assert!(!forge.commit_messages().is_empty(), "a commit message was sent");
        assert!(!forge.request_bodies().is_empty(), "a request body was sent");
        for text in forge.request_bodies().iter().chain(&forge.commit_messages()) {
            assert!(text.contains("\nCarried: 1.1.0\n"), "the carried tag is named: {text}");
            assert!(
                text.contains("\nRebuilt on base, replacing the branch head\n"),
                "the reset is named: {text}"
            );
        }
    }

    /// A reset that carries nothing still tells the reviewer the branch head was replaced.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stale_rebuild_without_a_carry_names_the_reset_but_no_carried_line() {
        let (registry, digest) = seed_tags(&["1.0.0", "2.0.0"]);
        let shared = committed_root(serde_json::json!({
            "1.0.0": { "content": digest, "observed": "2026-07-01T00:00:00Z" }
        }));
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &shared)
            .with_cas_object("base", &digest)
            .with_root("branch", &shared)
            .stale_with(pull_request(5));

        let outcome = run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["2.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the stale rebuild lands");

        assert_eq!(outcome.ref_update, Some(RefUpdate::Reset));
        assert!(!forge.commit_messages().is_empty(), "a commit message was sent");
        assert!(!forge.request_bodies().is_empty(), "a request body was sent");
        for text in forge.request_bodies().iter().chain(&forge.commit_messages()) {
            assert!(!text.contains("Carried:"), "nothing was carried: {text}");
            assert!(
                text.contains("\nRebuilt on base, replacing the branch head\n"),
                "the reset is named: {text}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_fast_forward_without_a_carry_adds_neither_line_to_the_body() {
        let (registry, _) = seed_tags(&["2.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})));

        let outcome = run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["2.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the announce lands");

        assert_eq!(outcome.branch_state, Some(BranchStateKind::Absent));
        assert_eq!(outcome.base_sha.as_deref(), Some("base"));
        assert_eq!(outcome.ref_update, Some(RefUpdate::FastForward));
        assert!(outcome.carried.is_empty(), "nothing was carried");

        let bodies = forge.request_bodies();
        assert!(!bodies.is_empty(), "a request body was sent");
        for text in bodies.iter().chain(&forge.commit_messages()) {
            assert!(
                !text.contains("Carried:") && !text.contains("Rebuilt on"),
                "no carry and no reset: {text}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stale_refresh_commits_the_object_of_a_carried_durable_row_whose_tag_is_gone() {
        let (digest, path, bytes) = branch_only_object();
        let registry = StubTransportData::new();
        probes_answer_manifest_unknown(&registry, 1);
        let forge = stale_forge_carrying(&digest, &path, &bytes);

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("the stale rebuild lands");

        assert_eq!(outcome.durable_missing, strings(&["1.1.0"]));
        let commits = forge.commits();
        assert_eq!(commits.len(), 1);
        assert_eq!(
            put_at(&commits[0], &path),
            Some(bytes.as_slice()),
            "the kept row keeps its object"
        );
    }

    /// The base already names the carried row's digest under another tag, so its object is in the
    /// base tree: the stale head is never asked for it, and the row is kept, not re-observed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_carried_digest_the_base_already_names_is_not_read_from_the_head() {
        let (digest, path, bytes) = branch_only_object();
        let (registry, _) = seed_tags(&["3.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root(
                "base",
                &committed_root(serde_json::json!({ "2.0.0": durable_row(&digest) })),
            )
            .with_file("base", &path, &bytes)
            .with_root(
                "branch",
                &committed_root(serde_json::json!({ "1.1.0": durable_row(&digest) })),
            )
            .stale_with(pull_request(5));

        let outcome = run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["3.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the stale rebuild lands");

        assert_eq!(outcome.carried, strings(&["1.1.0"]), "the row is carried, not dropped");
        assert!(
            committed_root_bytes(&forge.commits()[0]).contains("1.1.0"),
            "the carried row rides the rebuild"
        );
        assert!(
            !forge.object_reads().contains(&path),
            "the head is not read for an object the base holds: {:?}",
            forge.object_reads()
        );
    }

    /// A carried row whose `content` is not a string names no object: it is re-observed from the
    /// registry, never carried bare into the index.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_carried_row_without_a_readable_digest_is_re_observed() {
        let (registry, listed) = seed_tags(&["1.1.0", "2.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root(
                "branch",
                &committed_root(serde_json::json!({
                    "1.1.0": { "content": 5, "observed": "2026-07-01T00:00:00Z" }
                })),
            )
            .stale_with(pull_request(5));

        run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["2.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the stale rebuild lands");

        let root: Value =
            serde_json::from_str(&committed_root_bytes(&forge.commits()[0])).expect("the committed root is JSON");
        assert_eq!(
            root["tags"]["1.1.0"]["content"],
            Value::String(listed.clone()),
            "the row follows the registry"
        );
        assert!(
            put_at(&forge.commits()[0], &object(&listed, "json")).is_some(),
            "the re-observed object is committed"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_race_retry_commits_every_carried_object() {
        let (digest, path, bytes) = branch_only_object();
        let (registry, _) = seed_tags(&["2.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &committed_root(serde_json::json!({})))
            .with_root("moved", &committed_root(serde_json::json!({})))
            .with_root(
                "branch",
                &committed_root(serde_json::json!({ "1.1.0": durable_row(&digest) })),
            )
            .with_file("branch", &path, &bytes)
            .stale_with(pull_request(5))
            .failing_commits(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["2.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the rebuild retries and lands");

        let commits = forge.commits();
        assert_eq!(commits.len(), 2);
        assert_eq!(
            put_at(&commits[1], &path),
            Some(bytes.as_slice()),
            "the retry carries the object too"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_reference_the_base_already_holds_is_accepted_without_a_put() {
        let (digest, path, bytes) = branch_only_object();
        let forge = FakeForge::new().with_file(BASE_SHA, &path, &bytes);
        let new_root = committed_root(serde_json::json!({ "1.1.0": durable_row(&digest) }));
        let base_root = committed_root(serde_json::json!({}));

        refuse_unwritten_refs(
            &forge,
            &index_repo(),
            BASE_SHA,
            "acme/widget",
            &new_root,
            &base_root,
            &BTreeMap::new(),
        )
        .await
        .expect("an object on the base needs no put");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_reference_neither_written_nor_on_the_base_is_refused() {
        let (digest, path, _) = branch_only_object();
        let forge = FakeForge::new();
        let new_root = committed_root(serde_json::json!({ "1.1.0": durable_row(&digest) }));
        let base_root = committed_root(serde_json::json!({}));

        let error = refuse_unwritten_refs(
            &forge,
            &index_repo(),
            BASE_SHA,
            "acme/widget",
            &new_root,
            &base_root,
            &BTreeMap::new(),
        )
        .await
        .expect_err("the hole is refused");

        assert!(
            matches!(&error, AnnounceError::RootReferencesUnwrittenObject { path: named } if *named == path),
            "{error:?}"
        );
        assert!(forge.commits().is_empty(), "nothing was pushed");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_reference_the_base_root_already_records_is_never_probed() {
        let (digest, _, _) = branch_only_object();
        let forge = FakeForge::new().failing_reads();
        let root = committed_root(serde_json::json!({ "1.1.0": durable_row(&digest) }));

        refuse_unwritten_refs(
            &forge,
            &index_repo(),
            BASE_SHA,
            "acme/widget",
            &root,
            &root,
            &BTreeMap::new(),
        )
        .await
        .expect("an inherited hole is tolerated without a probe");
    }

    /// An object the branch head lacks, or holds under bytes that do not hash to the row's
    /// digest, cannot be copied: the tag is re-observed and the row follows the registry.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_carried_object_the_head_cannot_supply_is_re_observed_from_the_registry() {
        let (digest, path, _) = branch_only_object();
        for head_bytes in [None, Some(b"not the object".as_slice())] {
            let (registry, served) = seed_tags(&["2.0.0", "1.1.0"]);
            let mut forge = stale_forge_carrying(&digest, &path, b"");
            forge.files.clear();
            if let Some(bytes) = head_bytes {
                forge = forge.with_file("branch", &path, bytes);
            }

            run_announce(
                &forge,
                TagSelection::UnionFile(strings(&["2.0.0"])),
                AnnounceTarget::Direct,
                registry,
            )
            .await
            .expect("the stale rebuild lands");

            let commit = &forge.commits()[0];
            assert!(
                put_at(commit, &object(&served, "json")).is_some(),
                "the re-observed tag's object is committed ({head_bytes:?})"
            );
            assert_eq!(
                tag_row(committed_root_bytes(commit).as_bytes(), "1.1.0")["content"],
                served,
                "the row now names what the registry serves ({head_bytes:?})"
            );
            assert!(
                put_at(commit, &path).is_none(),
                "the unverifiable bytes are never committed"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_carried_row_with_no_object_and_no_tag_is_dropped() {
        let (digest, path, _) = branch_only_object();
        let (registry, _) = seed_tags(&["2.0.0"]);
        probes_answer_manifest_unknown(&registry, 1);
        let mut forge = stale_forge_carrying(&digest, &path, b"");
        forge.files.clear();

        let outcome = run_announce(
            &forge,
            TagSelection::UnionFile(strings(&["2.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("a row nothing backs is dropped, not refused");

        assert_eq!(outcome.removed, strings(&["1.1.0"]));
        assert!(
            outcome.carried.is_empty(),
            "a dropped tag is not reported as carried: {:?}",
            outcome.carried
        );
        let commit = &forge.commits()[0];
        assert_eq!(
            tag_keys(committed_root_bytes(commit).as_bytes()),
            strings(&["2.0.0"]),
            "no row survives without its object"
        );
        let bodies = forge.request_bodies();
        assert!(!bodies.is_empty(), "a request body was sent");
        for text in bodies.iter().chain(&forge.commit_messages()) {
            assert!(
                !text.contains("Carried:"),
                "a dropped tag is not named as carried: {text}"
            );
        }
    }

    /// S-024's half that announce controls: an unchanged run on a live branch
    /// makes the open call and **no commit at all**.
    ///
    /// Whether that call then writes anything is the transport's contract
    /// (C-042) and is proved at the acceptance layer; what the orchestration
    /// owes is that it never commits on this path.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unchanged_live_branch_opens_the_request_and_commits_nothing() {
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("branch", &unchanged_root("1.0.0", &digest))
            .with_cas_object("branch", &digest);

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("an unchanged live branch ensures its request");

        assert_eq!(outcome.status, AnnounceStatus::Unchanged);
        assert!(
            outcome.pull_request.is_some(),
            "the request the branch may lack is ensured"
        );
        assert_eq!(forge.opens(), 1, "exactly one open call");
        assert!(forge.commits().is_empty(), "an unchanged run commits nothing");
    }

    /// A root that already names the observed object while the base tree lacks it: the regenerated
    /// bytes match, so only the tree can say the object is missing.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_rerun_over_a_missing_object_commits_it_instead_of_reporting_unchanged() {
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest));

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("the rerun lands");

        assert_eq!(outcome.status, AnnounceStatus::Updated);
        let commits = forge.commits();
        assert_eq!(commits.len(), 1, "the missing object is committed");
        assert!(
            put_at(&commits[0], &object(&digest, "json")).is_some(),
            "the object the base lacked is written"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_rerun_over_a_missing_object_reports_updated_under_output() {
        let directory = tempfile::TempDir::new().expect("a scratch directory");
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest));

        let outcome = run_announce(
            &forge,
            TagSelection::Refresh,
            AnnounceTarget::Out(directory.path().to_path_buf()),
            registry,
        )
        .await
        .expect("--output writes on every run");

        assert_eq!(outcome.status, AnnounceStatus::Updated);
        assert!(
            outcome.written_paths.contains(&object(&digest, "json")),
            "the object path the base lacked is listed: {:?}",
            outcome.written_paths
        );
    }

    /// The control for the two above: the same rerun with the object present stays a no-op, and
    /// the probe that proved it was issued.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_rerun_over_a_present_object_stays_unchanged_after_probing_it() {
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest))
            .with_cas_object("base", &digest);

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("the rerun reports");

        assert_eq!(outcome.status, AnnounceStatus::Unchanged);
        assert!(forge.commits().is_empty());
        assert_eq!(forge.object_reads(), vec![object(&digest, "json")]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_changed_run_probes_no_object() {
        let (registry, _) = seed_tags(&["0.9.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &root_with_a_moved_tag());

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("the changed run lands");

        assert_eq!(outcome.status, AnnounceStatus::Updated);
        assert!(
            forge.object_reads().is_empty(),
            "a run that changes the root pays no probe: {:?}",
            forge.object_reads()
        );
    }

    /// `count` object writes at distinct digests, and the same paths served at `sha` when `present`.
    fn object_writes(count: usize, sha: &str, present: bool) -> (BTreeMap<String, FileChange>, FakeForge) {
        let mut files = BTreeMap::from([(ROOT_PATH.to_string(), FileChange::Put(b"{}".to_vec()))]);
        let mut forge = FakeForge::new().yielding_reads();
        for index in 0..count {
            let path = object(&format!("sha256:{index:064x}"), "json");
            if present {
                forge = forge.with_file(sha, &path, b"{}");
            }
            files.insert(path, FileChange::Put(b"{}".to_vec()));
        }
        (files, forge)
    }

    /// A rerun touching many objects must not pay one round trip per object in turn.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_object_probe_overlaps_its_reads_within_a_bound() {
        let (files, forge) = object_writes(20, BASE_SHA, true);

        let absent = has_object_absent_at(&forge, &index_repo(), BASE_SHA, ROOT_PATH, &files)
            .await
            .expect("the probe reads");

        assert!(!absent, "every object is present");
        let in_flight = forge.max_reads_in_flight();
        assert!(in_flight > 1, "the reads overlap, got {in_flight} in flight");
        assert!(in_flight <= 8, "the overlap is bounded, got {in_flight} in flight");
    }

    /// The first absent object answers the probe; the remaining objects are not read to completion.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_object_probe_stops_at_the_first_absent_object() {
        let (files, forge) = object_writes(20, BASE_SHA, false);

        let absent = has_object_absent_at(&forge, &index_repo(), BASE_SHA, ROOT_PATH, &files)
            .await
            .expect("the probe reads");

        assert!(absent);
        let reads = forge.object_reads().len();
        assert!(
            reads <= 8,
            "no read starts past the concurrency bound, got {reads} of 20"
        );
    }

    /// The retry's no-op check asks the tree it rebuilt on, not only the winner's root bytes.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_byte_identical_retry_over_a_missing_object_commits_it() {
        let (registry, digest) = seed_tags(&["0.9.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base"), Some("moved")])
            .with_root("base", &root_with_a_moved_tag())
            .with_root("moved", &unchanged_root("0.9.0", &digest))
            .failing_opens(vec![Some(ForgeError::NonFastForward {
                branch: BRANCH.to_string(),
            })]);

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("the retry lands");

        assert_eq!(outcome.status, AnnounceStatus::Updated);
        let commits = forge.commits();
        assert_eq!(commits.len(), 2, "the retry commits the object the winner lacks");
        assert!(put_at(&commits[1], &object(&digest, "json")).is_some());
    }

    // ── S-005: the unclaimed-namespace signal ────────────────────────────────

    /// An absent committed root is an unclaimed package, raised from the
    /// orchestration's own read rather than only from the classifier's table.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_absent_committed_root_is_an_unclaimed_namespace() {
        let (registry, _) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new().with_ref(MAIN_REF, &[Some("base")]);

        let result = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry).await;

        assert!(
            matches!(result, Err(AnnounceError::UnclaimedPackage { .. })),
            "a package with no committed root goes through the human lane"
        );
    }

    // ── #477: the committed root's `name` is checked ─────────────────────────

    /// The three shapes a root's `name` can have against the identifier the run
    /// announces: matching (the run proceeds), differing, and absent.
    ///
    /// The differing and absent halves are refused at `DataError`, and the
    /// refusal costs **zero** registry requests — the check sits immediately
    /// after the root-shape check, before the SSRF pre-flight and before the
    /// first observe, so announcing into somebody else's entry cannot
    /// half-happen. The matching half is not decoration: without it a check
    /// that refused every root would pass both refusal assertions.
    ///
    /// Reds on deleting the check (differing and absent both become `Ok`) and
    /// on reading `name` with a `.unwrap_or(expected)`-shaped default (the
    /// absent half becomes `Ok`).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_committed_root_naming_another_package_is_refused_before_any_registry_call() {
        // Matching: the fixture root names `ocx.sh/acme/widget` and the request
        // announces exactly that, so the run reaches the registry and succeeds.
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &unchanged_root("1.0.0", &digest))
            .with_cas_object("base", &digest);
        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("a root whose name agrees announces");
        assert_eq!(outcome.status, AnnounceStatus::Unchanged);

        // Differing: the same root under another registry's name.
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let mut other = unchanged_root("1.0.0", &digest);
        other["name"] = Value::from("other.example/acme/widget");
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &other);
        let result = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry.clone()).await;
        let Err(AnnounceError::RootNameMismatch {
            committed, expected, ..
        }) = result
        else {
            panic!("a root naming another package must be refused, got {result:?}");
        };
        assert_eq!(committed, "other.example/acme/widget");
        assert_eq!(expected, "ocx.sh/acme/widget", "the one spelling is claim::root_name");
        assert!(
            registry.read().calls.is_empty(),
            "the refusal precedes every registry request: {:?}",
            registry.read().calls
        );

        // Absent: fail closed, with an empty `committed` the message renders
        // as its own sentence rather than as `names , not …`.
        let (registry, digest) = seed_tags(&["1.0.0"]);
        let mut nameless = unchanged_root("1.0.0", &digest);
        nameless
            .as_object_mut()
            .expect("the fixture root is an object")
            .remove("name");
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &nameless);
        let result = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry).await;
        let Err(error @ AnnounceError::RootNameMismatch { .. }) = result else {
            panic!("a root with no name at all must be refused, got {result:?}");
        };
        let message = error.to_string();
        assert!(
            message.contains("carries no name") && message.contains("ocx.sh/acme/widget"),
            "the message must say what is missing and what was expected: {message}"
        );
    }

    // ── #487: a description-only refresh ─────────────────────────────────────

    /// A claimed but unreleased package carries `"tags": {}`, and `--refresh`
    /// over it used to collapse into `NoCuratedTags` (exit 64) before the
    /// description was ever observed.
    ///
    /// The run now completes with an empty curated set and reports `unchanged`
    /// — `AnnounceStatus` stays two-valued, and `desc_status` is the field that
    /// discriminates a description-only pass.
    ///
    /// Reds on restoring the unconditional empty-set refusal in
    /// `pipeline::resolve_curated_tags`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_refresh_over_a_claimed_but_unreleased_root_is_a_description_pass() {
        let (registry, _) = seed_tags(&[]);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})));

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, registry)
            .await
            .expect("an empty committed tag set is nothing to curate, not a usage error");

        assert_eq!(
            outcome.status,
            AnnounceStatus::Unchanged,
            "no tag and no description moved"
        );
        assert_eq!(outcome.desc_status, AnnounceStatus::Unchanged);
        assert!(forge.commits().is_empty(), "an unchanged run commits nothing");
    }

    /// The same run once the package publishes a description: the empty tag set
    /// still carries no version, the `__ocx.desc` observation moves, and the two
    /// existing status words say so — `updated` overall, `updated` on the
    /// description. No third outcome word was needed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_description_only_refresh_reports_updated_through_desc_status() {
        let directory = tempfile::TempDir::new().expect("a scratch directory");
        let data = StubTransportData::new();
        let readme_hex = seed_description(&data);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})));

        let outcome = run_announce(
            &forge,
            TagSelection::Refresh,
            AnnounceTarget::Out(directory.path().to_path_buf()),
            data,
        )
        .await
        .expect("a description-only refresh succeeds");

        assert_eq!(outcome.status, AnnounceStatus::Updated);
        assert_eq!(outcome.desc_status, AnnounceStatus::Updated);
        assert!(
            outcome
                .written_paths
                .iter()
                .any(|path| path.ends_with(&format!("{readme_hex}.md"))),
            "the readme blob rides out with the root: {:?}",
            outcome.written_paths
        );
    }

    // ── removal: what a run does with a tag the registry no longer serves ────

    const EARLIER_STAMP: &str = "2026-07-01T00:00:00Z";

    /// A committed row without an `ephemeral` marker.
    fn durable_row(content: &str) -> Value {
        serde_json::json!({ "content": content, "observed": EARLIER_STAMP })
    }

    fn ephemeral_row(content: &str) -> Value {
        serde_json::json!({ "content": content, "observed": EARLIER_STAMP, "ephemeral": true })
    }

    fn publisher_over(data: &StubTransportData) -> Publisher {
        Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))))
    }

    /// Queue `count` follow-up probe answers of `ManifestUnknown`; the probe
    /// queue is consumed in call order, so identical answers stay unambiguous
    /// however the reads interleave.
    fn probes_answer_manifest_unknown(data: &StubTransportData, count: usize) {
        data.write().probe_results = (0..count)
            .map(|_| Ok(ManifestPresence::Absent(NotFoundCode::ManifestUnknown)))
            .collect();
    }

    fn tag_keys(root_bytes: &[u8]) -> Vec<String> {
        let root: Value = serde_json::from_slice(root_bytes).expect("the root is JSON");
        root["tags"]
            .as_object()
            .expect("the root carries a tags object")
            .keys()
            .cloned()
            .collect()
    }

    fn tag_row(root_bytes: &[u8], tag: &str) -> Value {
        let root: Value = serde_json::from_slice(root_bytes).expect("the root is JSON");
        root["tags"][tag].clone()
    }

    fn pulls(data: &StubTransportData) -> usize {
        data.read()
            .calls
            .iter()
            .filter(|call| *call == "pull_manifest_raw")
            .count()
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    /// Everything a directory holds, so "nothing was written" is an assertion
    /// about the directory rather than about one path.
    fn directory_entries(directory: &std::path::Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(directory)
            .expect("the scratch directory exists")
            .map(|entry| entry.expect("a readable entry").path())
            .collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refresh_removes_a_vanished_row_when_it_is_ephemeral() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let root = committed_root(serde_json::json!({
            "1.0.0": durable_row(&served),
            "2.0.0": ephemeral_row(&digest('b')),
        }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::Refresh),
        )
        .await
        .expect("a vanished ephemeral row is removed, not refused");

        assert_eq!(rebuilt.removed, strings(&["2.0.0"]));
        assert!(rebuilt.durable_missing.is_empty());
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["1.0.0"]));
        assert_eq!(
            data.read().probe_calls.len(),
            1,
            "one follow-up probe, for the one tag that read absent"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refresh_keeps_and_reports_a_vanished_durable_row() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let kept = durable_row(&digest('b'));
        let root = committed_root(serde_json::json!({
            "1.0.0": durable_row(&served),
            "2.0.0": kept,
        }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::Refresh),
        )
        .await
        .expect("a vanished durable row is kept, not refused");

        assert!(rebuilt.removed.is_empty());
        assert_eq!(rebuilt.durable_missing, strings(&["2.0.0"]));
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["1.0.0", "2.0.0"]));
        assert_eq!(
            tag_row(&rebuilt.root_bytes, "2.0.0"),
            kept,
            "the kept row is carried byte for byte"
        );
    }

    /// A row with an explicit `false` marker is durable: only `true` makes a row ephemeral.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_row_marked_ephemeral_false_is_kept_like_any_durable_row() {
        let data = StubTransportData::new();
        probes_answer_manifest_unknown(&data, 1);
        let root = committed_root(serde_json::json!({
            "2.0.0": { "content": digest('b'), "observed": EARLIER_STAMP, "ephemeral": false },
        }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::Refresh),
        )
        .await
        .expect("a false marker does not authorise a removal");

        assert!(rebuilt.removed.is_empty());
        assert_eq!(rebuilt.durable_missing, strings(&["2.0.0"]));
    }

    /// Naming a tag is the reviewed act that authorises removing a durable row,
    /// and `--tags-file` re-observes only what it lists.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tags_file_naming_a_vanished_durable_row_removes_it_and_touches_no_other_row() {
        let data = StubTransportData::new();
        probes_answer_manifest_unknown(&data, 1);
        let untouched = durable_row(&digest('a'));
        let root = committed_root(serde_json::json!({
            "1.0.0": untouched,
            "2.0.0": durable_row(&digest('b')),
        }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::UnionFile(strings(&["2.0.0"]))),
        )
        .await
        .expect("a named durable row is removed");

        assert_eq!(rebuilt.removed, strings(&["2.0.0"]));
        assert!(rebuilt.durable_missing.is_empty());
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["1.0.0"]));
        assert_eq!(tag_row(&rebuilt.root_bytes, "1.0.0"), untouched);
        assert_eq!(pulls(&data), 1, "the unlisted committed row was never read");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_tags_list_naming_a_vanished_durable_row_removes_it() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let root = committed_root(serde_json::json!({
            "1.0.0": durable_row(&served),
            "2.0.0": durable_row(&digest('b')),
        }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::Replace(strings(&["1.0.0", "2.0.0"]))),
        )
        .await
        .expect("a named durable row is removed");

        assert_eq!(rebuilt.removed, strings(&["2.0.0"]));
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["1.0.0"]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_vanished_tag_with_no_committed_row_is_unresolved() {
        let data = StubTransportData::new();
        probes_answer_manifest_unknown(&data, 1);
        let root = committed_root(serde_json::json!({}));

        let Err(error) = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::Replace(strings(&["9.9.9"]))),
        )
        .await
        else {
            panic!("a tag with nothing to remove and nothing to serve is a typo, not a no-op");
        };

        assert!(
            matches!(error, AnnounceError::UnresolvedTag { ref tag, .. } if tag == "9.9.9"),
            "got {error:?}"
        );
    }

    /// Only `ManifestUnknown` may remove a row: `registry:2` answers it for an
    /// absent repository too, so the other codes name a fault, not a deletion.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_not_found_other_than_manifest_unknown_is_unresolved_and_removes_nothing() {
        for code in [NotFoundCode::NameUnknown, NotFoundCode::Unspecified] {
            let data = StubTransportData::new();
            data.write().probe_results = vec![Ok(ManifestPresence::Absent(code))];
            let root = committed_root(serde_json::json!({ "2.0.0": ephemeral_row(&digest('b')) }));

            let Err(error) = rebuild(
                &publisher_over(&data),
                &FakeForge::new(),
                &root,
                &request(TagSelection::Refresh),
            )
            .await
            else {
                panic!("{code:?} must not remove a row");
            };

            assert!(
                matches!(error, AnnounceError::UnresolvedTag { .. }),
                "{code:?}: got {error:?}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_not_found_other_than_manifest_unknown_writes_nothing_to_out() {
        for code in [NotFoundCode::NameUnknown, NotFoundCode::Unspecified] {
            let directory = tempfile::TempDir::new().expect("a scratch directory");
            let data = StubTransportData::new();
            data.write().probe_results = vec![Ok(ManifestPresence::Absent(code))];
            let forge = FakeForge::new().with_ref(MAIN_REF, &[Some("base")]).with_root(
                "base",
                &committed_root(serde_json::json!({ "2.0.0": ephemeral_row(&digest('b')) })),
            );

            let result = run_announce(
                &forge,
                TagSelection::Refresh,
                AnnounceTarget::Out(directory.path().to_path_buf()),
                data,
            )
            .await;

            assert!(
                matches!(result, Err(AnnounceError::UnresolvedTag { .. })),
                "{code:?}: the run refuses"
            );
            assert!(
                directory_entries(directory.path()).is_empty(),
                "{code:?}: nothing was written"
            );
        }
    }

    /// A push landed between the read that found the tag absent and the probe
    /// that found it present.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tag_that_appears_between_the_read_and_the_probe_fails_the_run_and_writes_nothing() {
        let directory = tempfile::TempDir::new().expect("a scratch directory");
        let data = StubTransportData::new();
        data.write().probe_results = vec![Ok(ManifestPresence::Present(ocx_oci::Digest::Sha256("c".repeat(64))))];
        let forge = FakeForge::new().with_ref(MAIN_REF, &[Some("base")]).with_root(
            "base",
            &committed_root(serde_json::json!({ "2.0.0": ephemeral_row(&digest('b')) })),
        );

        let result = run_announce(
            &forge,
            TagSelection::Refresh,
            AnnounceTarget::Out(directory.path().to_path_buf()),
            data,
        )
        .await;

        assert!(
            matches!(result, Err(AnnounceError::ObserveRaced { ref tag, .. }) if tag == "2.0.0"),
            "the raced tag is named"
        );
        assert!(directory_entries(directory.path()).is_empty(), "nothing was written");
    }

    /// Two vanished rows under `--refresh`, one ephemeral and one durable: the
    /// never-deleting selection's guard must not read the confirmed removal as a
    /// lost tag, and must not hide the kept row either.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_refresh_that_removes_one_row_and_keeps_another_is_not_a_dropped_tag() {
        let data = StubTransportData::new();
        probes_answer_manifest_unknown(&data, 2);
        let root = committed_root(serde_json::json!({
            "1.0.0": ephemeral_row(&digest('a')),
            "2.0.0": durable_row(&digest('b')),
        }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::Refresh),
        )
        .await
        .expect("a confirmed removal is exempt from the dropped-tags guard");

        assert_eq!(rebuilt.removed, strings(&["1.0.0"]));
        assert_eq!(rebuilt.durable_missing, strings(&["2.0.0"]));
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["2.0.0"]));
    }

    // ── --tags-from-registry is a sync ───────────────────────────────────────

    /// A committed row the listing lacks is asked for by GET before it counts
    /// as gone; a registry that still serves it keeps the row and reports nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn from_registry_asks_for_a_committed_row_the_listing_lacks_before_counting_it_gone() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        seed_index(&data, "2.0.0");
        data.write().tags = vec![vec!["2.0.0".to_string()]];
        let root = committed_root(serde_json::json!({ "1.0.0": ephemeral_row(&served) }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::FromRegistry),
        )
        .await
        .expect("a row the registry still serves survives a listing that lacks it");

        assert!(rebuilt.removed.is_empty());
        assert!(rebuilt.durable_missing.is_empty());
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["1.0.0", "2.0.0"]));
        assert_eq!(
            pulls(&data),
            2,
            "the listed tag and the committed one the listing lacks were both read"
        );
        assert!(
            data.read().probe_calls.is_empty(),
            "a served tag needs no follow-up probe"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn from_registry_reports_a_durable_row_that_is_in_neither_the_listing_nor_the_registry() {
        let data = StubTransportData::new();
        seed_index(&data, "2.0.0");
        data.write().tags = vec![vec!["2.0.0".to_string()]];
        probes_answer_manifest_unknown(&data, 1);
        let root = committed_root(serde_json::json!({ "1.0.0": durable_row(&digest('b')) }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::FromRegistry),
        )
        .await
        .expect("a durable row reached only by the sync is kept");

        assert!(rebuilt.removed.is_empty());
        assert_eq!(rebuilt.durable_missing, strings(&["1.0.0"]));
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["1.0.0", "2.0.0"]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn from_registry_removes_an_ephemeral_row_that_is_in_neither_the_listing_nor_the_registry() {
        let data = StubTransportData::new();
        seed_index(&data, "2.0.0");
        data.write().tags = vec![vec!["2.0.0".to_string()]];
        probes_answer_manifest_unknown(&data, 1);
        let root = committed_root(serde_json::json!({ "1.0.0": ephemeral_row(&digest('b')) }));

        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::FromRegistry),
        )
        .await
        .expect("a vanished ephemeral row is removed by the sync");

        assert_eq!(rebuilt.removed, strings(&["1.0.0"]));
        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["2.0.0"]));
    }

    // ── --ephemeral marks what a run adds ────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn the_ephemeral_flag_marks_the_row_a_run_adds_and_no_other() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        seed_index(&data, "2.0.0");
        let root = committed_root(serde_json::json!({ "1.0.0": durable_row(&served) }));
        let mut ephemeral_request = request(TagSelection::UnionFile(strings(&["1.0.0", "2.0.0"])));
        ephemeral_request.ephemeral = true;

        let rebuilt = rebuild(&publisher_over(&data), &FakeForge::new(), &root, &ephemeral_request)
            .await
            .expect("the run adds one tag");

        assert_eq!(
            tag_row(&rebuilt.root_bytes, "2.0.0")["ephemeral"],
            serde_json::json!(true)
        );
        assert!(
            tag_row(&rebuilt.root_bytes, "1.0.0").get("ephemeral").is_none(),
            "an existing row keeps its marker, here none"
        );
    }

    // ── the commit and request body ──────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn the_body_of_a_removing_run_names_the_added_removed_and_kept_tags() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        seed_index(&data, "3.0.0");
        data.write().tags = vec![vec!["1.0.0".to_string(), "3.0.0".to_string()]];
        probes_answer_manifest_unknown(&data, 2);
        let root = committed_root(serde_json::json!({
            "1.0.0": durable_row(&served),
            "2.0.0": ephemeral_row(&digest('b')),
            "4.0.0": durable_row(&digest('c')),
        }));
        let rebuilt = rebuild(
            &publisher_over(&data),
            &FakeForge::new(),
            &root,
            &request(TagSelection::FromRegistry),
        )
        .await
        .expect("the sync adds, removes and keeps");

        assert_eq!(
            rebuilt.body,
            "Publisher-curated tag update for `acme/widget`.\n\
             \nAdded or updated: 3.0.0\n\
             \nRemoved: 2.0.0\n\
             \nKept, gone from the registry: 4.0.0\n",
            "each tag sits under its own label"
        );
    }

    // ── announce end to end ──────────────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn a_removal_reaches_the_written_root_and_the_outcome() {
        let directory = tempfile::TempDir::new().expect("a scratch directory");
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let forge = FakeForge::new().with_ref(MAIN_REF, &[Some("base")]).with_root(
            "base",
            &committed_root(serde_json::json!({
                "1.0.0": durable_row(&served),
                "2.0.0": ephemeral_row(&digest('b')),
            })),
        );

        let outcome = run_announce(
            &forge,
            TagSelection::Refresh,
            AnnounceTarget::Out(directory.path().to_path_buf()),
            data,
        )
        .await
        .expect("the removal is written");

        assert_eq!(outcome.status, AnnounceStatus::Updated);
        assert_eq!(outcome.removed, strings(&["2.0.0"]));
        assert!(outcome.durable_missing.is_empty());
        let written = std::fs::read(directory.path().join(ROOT_PATH)).expect("the root was written");
        assert_eq!(tag_keys(&written), strings(&["1.0.0"]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_kept_durable_row_changes_nothing_and_reports_unchanged() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root(
                "base",
                &committed_root(serde_json::json!({
                    "1.0.0": durable_row(&served),
                    "2.0.0": durable_row(&digest('b')),
                })),
            )
            .with_cas_object("base", &served);

        let outcome = run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, data)
            .await
            .expect("a kept row is not a failure");

        assert_eq!(outcome.status, AnnounceStatus::Unchanged);
        assert_eq!(outcome.durable_missing, strings(&["2.0.0"]));
        assert!(outcome.removed.is_empty());
        assert!(forge.commits().is_empty(), "nothing moved, so nothing is committed");
    }

    /// The removed row's index object leaves in the commit that stops
    /// referencing it, and the row that stays keeps its own.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_removed_rows_unshared_object_is_deleted_in_the_same_commit() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let forge = FakeForge::new().with_ref(MAIN_REF, &[Some("base")]).with_root(
            "base",
            &committed_root(serde_json::json!({
                "1.0.0": durable_row(&served),
                "2.0.0": ephemeral_row(&digest('b')),
            })),
        );

        run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, data)
            .await
            .expect("the removal commits");

        let commits = forge.commits();
        assert_eq!(commits.len(), 1);
        let files = &commits[0].0;
        assert!(
            matches!(files.get(&object(&digest('b'), "json")), Some(FileChange::Delete)),
            "the removed row's object is deleted: {:?}",
            files.keys().collect::<Vec<_>>()
        );
        assert!(
            !matches!(files.get(&object(&served, "json")), Some(FileChange::Delete)),
            "the carried row's object stays"
        );
    }

    /// The removed row shares its digest with a row that stays, so the one
    /// object both name is still referenced and must not be deleted.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_removed_rows_object_is_kept_while_another_row_still_references_it() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let forge = FakeForge::new().with_ref(MAIN_REF, &[Some("base")]).with_root(
            "base",
            &committed_root(serde_json::json!({
                "1.0.0": durable_row(&served),
                "2.0.0": ephemeral_row(&served),
            })),
        );

        run_announce(&forge, TagSelection::Refresh, AnnounceTarget::Direct, data)
            .await
            .expect("the removal commits");

        let commits = forge.commits();
        assert_eq!(commits.len(), 1);
        assert!(
            !commits[0].0.values().any(|change| matches!(change, FileChange::Delete)),
            "no object is deleted while a remaining row names it: {:?}",
            commits[0].0.keys().collect::<Vec<_>>()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_commit_links_the_run_its_request_does_not_and_both_name_the_removed_tags() {
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        probes_answer_manifest_unknown(&data, 1);
        let forge = FakeForge::new().with_ref(MAIN_REF, &[Some("base")]).with_root(
            "base",
            &committed_root(serde_json::json!({
                "1.0.0": durable_row(&served),
                "2.0.0": ephemeral_row(&digest('b')),
            })),
        );
        let mut with_url = request_to(TagSelection::Refresh, AnnounceTarget::Direct);
        with_url.run_url = Some("https://ci.example/run/7".to_string());

        announce(&publisher_over(&data), Some(&forge as &dyn Forge), with_url)
            .await
            .expect("the removal commits and opens");

        let message = forge.commit_messages().remove(0);
        let request_body = forge.request_bodies().remove(0);
        for (surface, text) in [("commit message", &message), ("request body", &request_body)] {
            assert!(text.contains("2.0.0"), "the {surface} names the removed tag: {text}");
        }
        assert!(
            message.contains("https://ci.example/run/7"),
            "the commit links the run: {message}"
        );
        // The request body doubles as a git push option, which must carry no link.
        assert!(
            !request_body.contains("http"),
            "the request body carries no link: {request_body}"
        );
    }

    /// An open request's stale branch may carry a row an earlier run
    /// removed; the rebuild re-proposes it, and the next announce that names the
    /// tag removes it again.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_row_a_stale_rebuild_re_proposes_is_removed_by_the_next_naming_announce() {
        let base = committed_root(serde_json::json!({}));
        let (registry, _) = seed_tags(&["1.0.0"]);
        let (carried_digest, carried_path, carried_bytes) = branch_only_object();
        let branch_root = committed_root(serde_json::json!({
            "9.0.0": ephemeral_row(&carried_digest),
        }));
        let stale = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("branch")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &base)
            .with_root("branch", &branch_root)
            .with_file("branch", &carried_path, &carried_bytes)
            .stale_with(pull_request(5));

        run_announce(
            &stale,
            TagSelection::UnionFile(strings(&["1.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("the stale rebuild lands");
        let proposed = stale.commits();
        assert_eq!(proposed.len(), 1);
        let re_proposed = committed_root_bytes(&proposed[0]);
        assert!(
            re_proposed.contains("9.0.0"),
            "the branch's row rides the rebuild: {re_proposed}"
        );
        assert_eq!(
            put_at(&proposed[0], &carried_path),
            Some(carried_bytes.as_slice()),
            "the re-proposed row rides with its object"
        );

        let (registry, _) = seed_tags(&["1.0.0"]);
        probes_answer_manifest_unknown(&registry, 1);
        let live = FakeForge::new()
            .with_ref(BRANCH_REF, &[Some("proposed")])
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &base)
            .with_root(
                "proposed",
                &serde_json::from_str::<Value>(&re_proposed).expect("the proposed root is JSON"),
            );

        let outcome = run_announce(
            &live,
            TagSelection::UnionFile(strings(&["9.0.0"])),
            AnnounceTarget::Direct,
            registry,
        )
        .await
        .expect("naming the tag removes it");

        assert_eq!(outcome.removed, strings(&["9.0.0"]));
        let commits = live.commits();
        assert_eq!(commits.len(), 1);
        assert!(
            !committed_root_bytes(&commits[0]).contains("9.0.0"),
            "the removed row is gone from the branch"
        );
        assert_eq!(
            tag_keys(committed_root_bytes(&commits[0]).as_bytes()),
            strings(&["1.0.0"])
        );
    }

    // ── an empty --tags-file is a no-op ──────────────────────────────────────

    /// The forge knows nothing here — no ref, no root — so any read yields an
    /// unclaimed-package error, and `Ok` is reachable only from a return ahead
    /// of every forge and branch step.
    async fn assert_a_no_op_before_any_forge_work(selection: TagSelection) {
        let data = StubTransportData::new();
        let forge = FakeForge::new().failing_reads();

        let outcome = run_announce(&forge, selection, AnnounceTarget::Direct, data.clone())
            .await
            .expect("a selection that names no version is a success that changes nothing");

        assert_eq!(outcome.status, AnnounceStatus::Unchanged);
        assert_eq!(
            outcome.branch, "indexbot-announce-acme-widget",
            "the branch a later run would use"
        );
        assert!(outcome.pull_request.is_none());
        assert!(outcome.removed.is_empty());
        assert!(outcome.durable_missing.is_empty());
        assert!(forge.commits().is_empty());
        assert_eq!(forge.opens(), 0);
        assert_eq!(forge.push_access_probes(), 0);
        assert_eq!(forge.mergeability_reads(), 0);
        assert!(
            data.read().calls.is_empty(),
            "no registry call: {:?}",
            data.read().calls
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_empty_tags_file_is_a_no_op_before_any_forge_work() {
        assert_a_no_op_before_any_forge_work(TagSelection::UnionFile(Vec::new())).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_tags_file_holding_only_reserved_tags_is_a_no_op_before_any_forge_work() {
        let keep = format!("__ocx.keep.sha256-{}", "a".repeat(64));
        assert_a_no_op_before_any_forge_work(TagSelection::UnionFile(vec![keep, "__ocx.desc".to_string()])).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_empty_tags_file_writes_nothing_to_out() {
        let directory = tempfile::TempDir::new().expect("a scratch directory");
        let forge = FakeForge::new().failing_reads();

        let outcome = run_announce(
            &forge,
            TagSelection::UnionFile(Vec::new()),
            AnnounceTarget::Out(directory.path().to_path_buf()),
            StubTransportData::new(),
        )
        .await
        .expect("an empty selection is a no-op for --output too");

        assert_eq!(outcome.status, AnnounceStatus::Unchanged);
        assert!(outcome.branch.is_empty(), "--output has no branch");
        assert!(outcome.written_paths.is_empty());
        assert!(directory_entries(directory.path()).is_empty());
    }

    /// A yank beside an empty file is work to do: it lands on its row, and every
    /// other row is carried byte for byte without a registry read.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_empty_tags_file_with_a_yank_yanks_and_carries_every_other_row() {
        let data = StubTransportData::new();
        let carried = ephemeral_row(&digest('b'));
        let root = committed_root(serde_json::json!({
            "1.0.0": durable_row(&digest('a')),
            "2.0.0": carried,
        }));
        let mut yanking = request(TagSelection::UnionFile(Vec::new()));
        yanking.yank = strings(&["1.0.0"]);
        yanking.yank_reason = "broken".to_string();

        let rebuilt = rebuild(&publisher_over(&data), &FakeForge::new(), &root, &yanking)
            .await
            .expect("the yank applies to a carried row");

        assert_eq!(tag_keys(&rebuilt.root_bytes), strings(&["1.0.0", "2.0.0"]));
        assert_eq!(tag_row(&rebuilt.root_bytes, "1.0.0")["yanked"]["reason"], "broken");
        assert_eq!(tag_row(&rebuilt.root_bytes, "2.0.0"), carried);
        assert_eq!(pulls(&data), 0, "no tag was given, so none was read");
    }

    /// `--tags` keeps its refusal: only the file form is a no-op.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_empty_tags_list_is_still_refused() {
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})));

        let result = run_announce(
            &forge,
            TagSelection::Replace(Vec::new()),
            AnnounceTarget::Direct,
            StubTransportData::new(),
        )
        .await;

        assert!(matches!(result, Err(AnnounceError::NoCuratedTags { .. })));
    }

    // ── observation reads the canonical registry ─────────────────────────────

    /// With a mirror configured for the physical host the tag still resolves,
    /// though the mirror serves nothing: the stub holds the manifest at the
    /// canonical address only, so a run that observed through the mirror
    /// could not resolve it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_observes_the_canonical_registry_when_a_mirror_is_configured() {
        let directory = tempfile::TempDir::new().expect("a scratch directory");
        let data = StubTransportData::new();
        let served = seed_index(&data, "1.0.0");
        let publisher = Publisher::new(ocx_oci::client::test_transport::mirrored_stub_client(
            &data,
            "127.0.0.1",
            "mirror.invalid",
            "mirrored",
        ));
        let forge = FakeForge::new()
            .with_ref(MAIN_REF, &[Some("base")])
            .with_root("base", &committed_root(serde_json::json!({})));

        let outcome = announce(
            &publisher,
            Some(&forge as &dyn Forge),
            request_to(
                TagSelection::Replace(strings(&["1.0.0"])),
                AnnounceTarget::Out(directory.path().to_path_buf()),
            ),
        )
        .await
        .expect("the tag resolves at its canonical address");

        assert_eq!(outcome.status, AnnounceStatus::Updated);
        let written = std::fs::read(directory.path().join(ROOT_PATH)).expect("the root was written");
        assert_eq!(tag_row(&written, "1.0.0")["content"], serde_json::json!(served));
        assert!(
            data.read().read_targets.iter().any(|target| target.1 == "127.0.0.1"),
            "the tag was read from the canonical host: {:?}",
            data.read().read_targets
        );
    }
}
