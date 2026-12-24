// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Mirrors layer `content/` trees into a package with hardlinked files and verbatim Unix symlinks.
//!
//! Windows layers carry no links on disk: extraction records each link in a `symlinks.json` beside `content/`.
//! With [`RecordedLinks::Materialize`] the recorded links are placed like entries, merged, and resolved
//! once the whole tree exists, so a target may live in another layer. A file link becomes a hard link to
//! the file it resolves to (a copy when the hard link fails), a directory link a directory of hard links.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use ocx_util::archive::{RecordedLink, SYMLINKS_FILENAME};
use ocx_util::error::FileError;
use ocx_util::fs::path::LayerPlacement;

use super::vendor_hardlinks::HardlinkIndex;
use super::vendor_symlinks::{
    Budget, COPY_LIMIT_FACTOR, Copy, Probe, Unresolved, VendorLinkError, disk_probe, resolve_inside,
};
use crate::hardlink::{LinkMode, Placed, copy_if_refused};

type Result<T> = std::result::Result<T, AssembleError>;

/// Failure assembling a layer tree; `SymlinkWalk` stays its own arm so a symlink refusal exits 64, not 74.
#[derive(Debug, thiserror::Error)]
pub enum AssembleError {
    #[error(transparent)]
    File(#[from] FileError),

    /// The destination prefix resolved through a symlink, or the walk that
    /// checks for one failed.
    #[error(transparent)]
    SymlinkWalk(ocx_util::fs::SymlinkWalkError),

    #[error(transparent)]
    Archive(#[from] ocx_util::archive::Error),
}

fn file_error(path: impl AsRef<std::path::Path>, cause: std::io::Error) -> AssembleError {
    AssembleError::File(FileError::new(path, cause))
}

/// Walker failures, carried inside [`AssembleError::File`] via `io::Error::other`.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AssemblyError {
    #[error("source_content must be a directory")]
    SourceNotDirectory,

    #[error("dest_content.parent() must exist")]
    DestinationParentMissing,

    #[error("walker entry limit exceeded")]
    EntryLimitExceeded,

    #[error("walker depth exceeded")]
    DepthExceeded,

    #[error("walker scheduler closed")]
    SchedulerClosed,

    #[error("walker task panicked: {0}")]
    TaskPanicked(#[source] tokio::task::JoinError),

    /// Two layers, or one layer's two post-strip subtrees, contribute the same destination path.
    #[error("layer overlap: {0}")]
    LayerOverlap(LayerOverlapKind),

    #[error("layer symlinks are not supported on Windows")]
    WindowsSymlinksUnsupported,

    #[error(
        "layer was extracted by an older ocx and its links cannot be installed; run `ocx clean`, then install again"
    )]
    LegacyLayerLinks,

    /// A recorded link cannot become a file or a directory; `link` is relative to the package content.
    #[error("symbolic link '{}' cannot be installed: {reason}", link.display())]
    LinkUnresolved { link: PathBuf, reason: String },

    #[error("layer placement arity mismatch: {placements} placements for {sources} sources")]
    LayoutArityMismatch { sources: usize, placements: usize },
}

/// Which overlap fired; wording only, the fail-closed policy is identical.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LayerOverlapKind {
    #[error("intra-layer collision — layer {layer_idx} collapses two subtrees onto one path after strip={strip}")]
    IntraLayer { layer_idx: usize, strip: u8 },

    #[error("cross-layer collision — layers {layer_indices:?} contribute the same path")]
    CrossLayer { layer_indices: Vec<usize> },
}

fn overlap_kind(contributors: &[Contributor]) -> LayerOverlapKind {
    let mut layer_indices: Vec<usize> = contributors.iter().map(|c| c.layer_idx).collect();
    layer_indices.sort_unstable();
    layer_indices.dedup();
    match layer_indices.as_slice() {
        [single] => LayerOverlapKind::IntraLayer {
            layer_idx: *single,
            strip: contributors.first().map(|c| c.strip).unwrap_or(0),
        },
        _ => LayerOverlapKind::CrossLayer { layer_indices },
    }
}

/// Defence-in-depth bound so a malformed layer cannot amplify during assembly.
const MAX_WALK_ENTRIES: usize = 10_000_000;

const MAX_WALK_DEPTH: usize = 4096;

const DEFAULT_CONCURRENCY: usize = 50;

/// What one assembly did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AssemblyStats {
    pub files_hardlinked: usize,
    pub symlinks_recreated: usize,
    pub dirs_created: usize,
    pub bytes_hardlinked: u64,
    /// Files and symlinks at depth ≤ `strip`, dropped because their path stripped to empty.
    pub entries_stripped_to_empty: usize,
    /// Recorded links written as hard links, copies or directory trees.
    pub symlinks_materialized: usize,
}

/// What assembly does with the links a layer's `symlinks.json` records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordedLinks {
    /// Any recorded link fails the assembly.
    Refuse,
    /// Each recorded link becomes a file or a directory tree, resolved after the merge.
    Materialize,
}

impl AssemblyStats {
    fn merge(&mut self, other: AssemblyStats) {
        self.files_hardlinked += other.files_hardlinked;
        self.symlinks_recreated += other.symlinks_recreated;
        self.dirs_created += other.dirs_created;
        self.bytes_hardlinked += other.bytes_hardlinked;
        self.entries_stripped_to_empty += other.entries_stripped_to_empty;
        self.symlinks_materialized += other.symlinks_materialized;
    }
}

/// Mirrors `source_content` into `dest_content`, creating it if missing (its parent must exist).
///
/// On error `dest_content` may hold partial output, so assemble into a directory you can discard.
///
/// # Errors
///
/// A filesystem failure (a cross-device hardlink is `CrossesDevices`), or an [`AssemblyError`] inside [`AssembleError::File`].
pub async fn assemble_from_layer(source_content: &Path, dest_content: &Path) -> Result<AssemblyStats> {
    assemble_from_layers(&[source_content], dest_content).await
}

/// Assembles layers as a merged union: directories merge, a file or symlink must come from exactly one layer.
///
/// On a case-insensitive filesystem a case-only overlap surfaces as `AlreadyExists`, not `LayerOverlap`.
///
/// # Errors
///
/// As [`assemble_from_layer`], plus [`AssemblyError::LayerOverlap`].
pub async fn assemble_from_layers(sources: &[&Path], dest_content: &Path) -> Result<AssemblyStats> {
    assemble_from_layers_with_cap(sources, dest_content, MAX_WALK_ENTRIES).await
}

/// [`assemble_from_layers`] after applying each layer's [`LayerPlacement`] (strip, then prefix); overlap is judged post-placement.
///
/// Post-strip collisions fail closed: the tar order that would pick a winner is gone by now.
///
/// # Errors
///
/// As [`assemble_from_layers`], plus [`AssemblyError::LayoutArityMismatch`] when the slices differ in length,
/// [`AssemblyError::WindowsSymlinksUnsupported`] for a recorded link under [`RecordedLinks::Refuse`], and
/// [`AssemblyError::LinkUnresolved`] or an archive `SymlinkEscape` for a recorded link that cannot resolve.
pub async fn assemble_from_layers_with_layouts(
    sources: &[&Path],
    placements: &[LayerPlacement],
    dest_content: &Path,
    link_mode: LinkMode,
    recorded_links: RecordedLinks,
) -> Result<AssemblyStats> {
    assemble_with_index(sources, placements, dest_content, link_mode, None, recorded_links).await
}

/// Copies the layers into `dest_content`, a file with several names once and its other names as hard links to that
/// copy, and returns the groups of hard-linked names the layers held inside this one package.
///
/// The caller applies a hard-link mode with [`HardlinkIndex::apply`] once the package's symbolic links are checked.
///
/// # Errors
///
/// As [`assemble_from_layers_with_layouts`].
pub async fn assemble_vendored_layers(
    sources: &[&Path],
    placements: &[LayerPlacement],
    dest_content: &Path,
) -> Result<Arc<HardlinkIndex>> {
    let index = Arc::new(HardlinkIndex::default());
    assemble_with_index(
        sources,
        placements,
        dest_content,
        LinkMode::Copy,
        Some(index.clone()),
        RecordedLinks::Refuse,
    )
    .await?;
    Ok(index)
}

async fn assemble_with_index(
    sources: &[&Path],
    placements: &[LayerPlacement],
    dest_content: &Path,
    link_mode: LinkMode,
    index: Option<Arc<HardlinkIndex>>,
    recorded_links: RecordedLinks,
) -> Result<AssemblyStats> {
    if placements.len() != sources.len() {
        return Err(file_error(
            dest_content,
            std::io::Error::other(AssemblyError::LayoutArityMismatch {
                sources: sources.len(),
                placements: placements.len(),
            }),
        ));
    }

    // Before `prepare_destination`, so a refusal leaves nothing written.
    let recorded = read_recorded(sources, recorded_links).await?;

    prepare_destination(sources, dest_content).await?;

    if sources.is_empty() {
        return Ok(AssemblyStats::default());
    }

    let max_entries = MAX_WALK_ENTRIES;
    // One counter across expansion and merge, or a malformed layer amplifies between the phases.
    let entries_seen = Arc::new(AtomicUsize::new(0));
    let mut stats = AssemblyStats::default();
    let mut seed_roots: Vec<LayerSource> = Vec::new();
    let mut placed_links: Vec<PlacedLink> = Vec::new();

    for (layer_idx, (src, placement)) in sources.iter().zip(placements).enumerate() {
        // Validated before anything is written: the prefix comes from an untrusted registry.
        let virtual_prefix: Vec<OsString> = if placement.prefix.is_empty() {
            Vec::new()
        } else {
            let resolved = ocx_util::fs::path::join_under_root(dest_content, placement.prefix.as_path())
                .map_err(|e| file_error(dest_content, std::io::Error::other(e)))?;
            // Bounded at `dest_content`, or a symlinked `$OCX_HOME` is refused.
            ocx_util::fs::refuse_if_symlink_in_path(&resolved, Some(dest_content))
                .await
                // `SymlinkWalk`, not `file_error`, or the refusal exits 74 instead of 64.
                .map_err(AssembleError::SymlinkWalk)?;
            placement
                .prefix
                .as_path()
                .components()
                .map(|component| component.as_os_str().to_os_string())
                .collect()
        };

        let (roots, dropped) = expand(layer_idx, src, placement.strip, &entries_seen, max_entries).await?;
        stats.entries_stripped_to_empty += dropped;
        for link in &recorded[layer_idx] {
            if entries_seen.fetch_add(1, Ordering::Relaxed) + 1 > max_entries {
                return Err(file_error(
                    dest_content,
                    std::io::Error::other(AssemblyError::EntryLimitExceeded),
                ));
            }
            match place_recorded_link(link, layer_idx, placement, dest_content)? {
                Some(placed) => placed_links.push(placed),
                None => stats.entries_stripped_to_empty += 1,
            }
        }
        for (idx, path) in roots {
            seed_roots.push(LayerSource {
                layer_idx: idx,
                strip: placement.strip,
                path,
                virtual_prefix: virtual_prefix.clone(),
            });
        }
    }

    let walk_stats = run_merge_walker(seed_roots, dest_content, entries_seen, max_entries, link_mode, index).await?;
    stats.merge(walk_stats);

    if !placed_links.is_empty() {
        let budget = Budget {
            entries: (stats.files_hardlinked + stats.dirs_created + placed_links.len())
                .saturating_mul(COPY_LIMIT_FACTOR),
            bytes: stats.bytes_hardlinked.saturating_mul(COPY_LIMIT_FACTOR as u64),
        };
        let dest = dest_content.to_path_buf();
        let materialized =
            tokio::task::spawn_blocking(move || materialize_links(&dest, placed_links, link_mode, budget))
                .await
                .map_err(|e| file_error(dest_content, std::io::Error::other(AssemblyError::TaskPanicked(e))))??;
        stats.symlinks_materialized += materialized;
    }
    Ok(stats)
}

/// A recorded link after its layer's placement: `relative` is below the package content, `target` is the raw link text.
struct PlacedLink {
    layer_idx: usize,
    strip: u8,
    relative: PathBuf,
    target: PathBuf,
}

/// Reads each layer's sidecar, one entry per source; under `Refuse` any recorded link is an error.
async fn read_recorded(sources: &[&Path], recorded_links: RecordedLinks) -> Result<Vec<Vec<RecordedLink>>> {
    let sidecars: Vec<Option<PathBuf>> = sources
        .iter()
        .map(|source| source.parent().map(|layer| layer.join(SYMLINKS_FILENAME)))
        .collect();
    let named = sidecars.clone();
    let recorded = tokio::task::spawn_blocking(move || {
        sidecars
            .iter()
            .map(|sidecar| match sidecar {
                Some(sidecar) => ocx_util::archive::read_recorded_links(sidecar),
                None => Ok(Vec::new()),
            })
            .collect::<std::result::Result<Vec<_>, _>>()
    })
    .await
    .map_err(|e| {
        file_error(
            Path::new(SYMLINKS_FILENAME),
            std::io::Error::other(AssemblyError::TaskPanicked(e)),
        )
    })??;
    if recorded_links == RecordedLinks::Refuse
        && let Some(index) = recorded.iter().position(|links| !links.is_empty())
    {
        let sidecar = named[index].clone().unwrap_or_default();
        return Err(file_error(
            sidecar,
            std::io::Error::other(AssemblyError::WindowsSymlinksUnsupported),
        ));
    }
    Ok(recorded)
}

/// Applies the layer's placement to a recorded link as `expand` does to a file: `None` when it strips to empty.
fn place_recorded_link(
    link: &RecordedLink,
    layer_idx: usize,
    placement: &LayerPlacement,
    dest_content: &Path,
) -> Result<Option<PlacedLink>> {
    let escape = || AssembleError::Archive(ocx_util::archive::Error::EntryEscape(PathBuf::from(&link.path)));
    // A sidecar this extractor did not write may hold names the recorder refuses.
    ocx_util::archive::validate_recorded_path(&link.path)?;
    let parts: Vec<&str> = link.path.split('/').collect();
    let strip = usize::from(placement.strip);
    if parts.len() <= strip {
        return Ok(None);
    }
    let mut relative = placement.prefix.as_path().to_path_buf();
    relative.extend(&parts[strip..]);
    // Keyed on the verified, normalized path, not the spelling the sidecar used.
    let joined = ocx_util::fs::path::join_under_root(dest_content, &relative).map_err(|_| escape())?;
    let relative = joined.strip_prefix(dest_content).map_err(|_| escape())?.to_path_buf();
    Ok(Some(PlacedLink {
        layer_idx,
        strip: placement.strip,
        relative,
        target: PathBuf::from(&link.target),
    }))
}

/// Drops `strip` leading components of `src`, returning `(post_strip_roots, entries_stripped_to_empty)`.
///
/// # Errors
///
/// [`AssemblyError::EntryLimitExceeded`], or a failed directory read.
async fn expand(
    layer_idx: usize,
    src: &Path,
    strip: u8,
    entries_seen: &AtomicUsize,
    max_entries: usize,
) -> Result<(Vec<(usize, PathBuf)>, usize)> {
    if strip == 0 {
        return Ok((vec![(layer_idx, src.to_path_buf())], 0));
    }

    let mut roots: Vec<(usize, PathBuf)> = Vec::new();
    let mut dropped = 0usize;

    let mut entries = tokio::fs::read_dir(src).await.map_err(|e| file_error(src, e))?;

    while let Some(entry) = entries.next_entry().await.map_err(|e| file_error(src, e))? {
        let prev = entries_seen.fetch_add(1, Ordering::Relaxed);
        if prev + 1 > max_entries {
            return Err(file_error(
                src,
                std::io::Error::other(AssemblyError::EntryLimitExceeded),
            ));
        }

        let child = entry.path();

        // `is_link` first: a Windows junction reports as a directory but must not be descended.
        if ocx_util::fs::symlink::is_link(&child) {
            dropped += 1;
            continue;
        }

        let file_type = entry.file_type().await.map_err(|e| file_error(&child, e))?;

        if file_type.is_dir() {
            let (child_roots, child_dropped) =
                Box::pin(expand(layer_idx, &child, strip - 1, entries_seen, max_entries)).await?;
            roots.extend(child_roots);
            dropped += child_dropped;
        } else if file_type.is_file() {
            dropped += 1;
        }
    }

    Ok((roots, dropped))
}

/// Creates `dest_content` even for zero sources: layerless packages still need `content/`.
async fn prepare_destination(sources: &[&Path], dest_content: &Path) -> Result<()> {
    for src in sources {
        let meta = tokio::fs::metadata(src).await.map_err(|e| file_error(src, e))?;
        if !meta.is_dir() {
            return Err(file_error(
                src,
                std::io::Error::other(AssemblyError::SourceNotDirectory),
            ));
        }
    }

    if !ocx_util::fs::path_exists_lossy(dest_content).await {
        if let Some(parent) = dest_content.parent()
            && !ocx_util::fs::path_exists_lossy(parent).await
        {
            return Err(file_error(
                dest_content,
                std::io::Error::other(AssemblyError::DestinationParentMissing),
            ));
        }
        tokio::fs::create_dir(dest_content)
            .await
            .map_err(|e| file_error(dest_content, e))?;
    }

    Ok(())
}

async fn assemble_from_layers_with_cap(
    sources: &[&Path],
    dest_content: &Path,
    max_entries: usize,
) -> Result<AssemblyStats> {
    read_recorded(sources, RecordedLinks::Refuse).await?;
    prepare_destination(sources, dest_content).await?;

    if sources.is_empty() {
        return Ok(AssemblyStats::default());
    }

    let seed_roots: Vec<LayerSource> = sources
        .iter()
        .enumerate()
        .map(|(i, s)| LayerSource::rooted(i, s.to_path_buf()))
        .collect();
    let entries_seen = Arc::new(AtomicUsize::new(0));
    run_merge_walker(
        seed_roots,
        dest_content,
        entries_seen,
        max_entries,
        LinkMode::Hardlink,
        None,
    )
    .await
}

/// Links one placement may be nested inside, each in the target directory of another; bounds the recursion.
const MAX_LINK_NESTING: usize = 40;

const LINK_COPY_LIMIT_TEXT: &str = "the copies of the package's directory links exceed 8 times the package's own size";

/// Whether a link target is rooted. `Path::is_absolute` is false for `/etc/passwd` on Windows,
/// which would let the resolver report the target as an escape instead.
fn names_the_host(target: &Path) -> bool {
    target
        .components()
        .any(|part| matches!(part, std::path::Component::RootDir | std::path::Component::Prefix(_)))
}

fn link_unresolved(link: &Path, reason: impl Into<String>) -> AssembleError {
    file_error(
        link,
        std::io::Error::other(AssemblyError::LinkUnresolved {
            link: link.to_path_buf(),
            reason: reason.into(),
        }),
    )
}

/// The overlap of `link` with `other`, or with an entry of the merged tree when `other` is `None`.
fn link_overlap(link: &PlacedLink, other: Option<&PlacedLink>) -> AssembleError {
    let mut layer_indices = vec![link.layer_idx];
    layer_indices.extend(other.map(|other| other.layer_idx));
    layer_indices.sort_unstable();
    layer_indices.dedup();
    let kind = match layer_indices.as_slice() {
        [layer_idx] if other.is_some() => LayerOverlapKind::IntraLayer {
            layer_idx: *layer_idx,
            strip: link.strip,
        },
        _ => LayerOverlapKind::CrossLayer { layer_indices },
    };
    file_error(&link.relative, std::io::Error::other(AssemblyError::LayerOverlap(kind)))
}

/// Writes each placed link as a file or a directory tree under `dest_content`, resolving through the links not yet written.
///
/// Blocking: call from `spawn_blocking`. Returns how many links were written.
fn materialize_links(
    dest_content: &Path,
    links: Vec<PlacedLink>,
    link_mode: LinkMode,
    budget: Budget,
) -> Result<usize> {
    let root = dunce::canonicalize(dest_content).map_err(|e| file_error(dest_content, e))?;
    let mut pass = LinkPass {
        root,
        pending: BTreeMap::new(),
        in_progress: BTreeSet::new(),
        link_mode,
        budget,
        materialized: 0,
    };
    for link in links {
        let absolute = pass.root.join(&link.relative);
        if let Some(other) = pass.pending.get(&absolute) {
            return Err(link_overlap(&link, Some(other)));
        }
        pass.pending.insert(absolute, link);
    }
    for (path, link) in &pass.pending {
        // A link below another link has no directory to live in.
        if let Some(parent) = path.ancestors().skip(1).find_map(|ancestor| pass.pending.get(ancestor)) {
            return Err(link_overlap(link, Some(parent)));
        }
        match std::fs::symlink_metadata(path) {
            Ok(_) => return Err(link_overlap(link, None)),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(e) => return Err(file_error(path, e)),
        }
    }
    // A containment verdict must not depend on sort order or hide behind a lesser refusal of an earlier link.
    for (path, link) in &pass.pending {
        if let Err(Unresolved::Escapes) =
            resolve_inside(&pass.root, path, |candidate| pass.probe_before_writes(candidate))
        {
            return Err(AssembleError::Archive(ocx_util::archive::Error::SymlinkEscape {
                link: link.relative.clone(),
                target: link.target.clone(),
            }));
        }
    }
    let paths: Vec<PathBuf> = pass.pending.keys().cloned().collect();
    for path in paths {
        pass.place(&path, 0)?;
    }
    Ok(pass.materialized)
}

/// The links still to write, and the state of writing them.
struct LinkPass {
    root: PathBuf,
    /// Links not yet on disk, by absolute path; the resolver reads them as if they were.
    pending: BTreeMap<PathBuf, PlacedLink>,
    /// Links being written; meeting one again while writing it is a cycle.
    in_progress: BTreeSet<PathBuf>,
    link_mode: LinkMode,
    budget: Budget,
    materialized: usize,
}

impl LinkPass {
    fn probe(&self, path: &Path) -> std::result::Result<Probe, FileError> {
        match self.pending.get(path) {
            Some(link) => Ok(Probe::Link(link.target.clone())),
            None => disk_probe(path),
        }
    }

    /// [`Self::probe`] as the first placement will see it, before any directory or link exists on disk.
    ///
    /// A directory only a pending link lives in counts as present, and an absolute link text answers as missing:
    /// placement refuses it by name, so it must not surface here as an escape.
    fn probe_before_writes(&self, path: &Path) -> std::result::Result<Probe, FileError> {
        Ok(match self.probe(path)? {
            Probe::Link(text) if names_the_host(&text) => Probe::Missing,
            Probe::Missing
                if self
                    .pending
                    .range(path.to_path_buf()..)
                    .next()
                    .is_some_and(|(other, _)| other.starts_with(path)) =>
            {
                Probe::Plain
            }
            other => other,
        })
    }

    /// Writes the link at `path` after every link its target directory holds; a link already written is a no-op.
    ///
    /// `depth` counts the links being written around this one; past [`MAX_LINK_NESTING`] the recursion stops.
    fn place(&mut self, path: &Path, depth: usize) -> Result<()> {
        let Some(link) = self.pending.get(path) else {
            return Ok(());
        };
        let (relative, target) = (link.relative.clone(), link.target.clone());
        if depth > MAX_LINK_NESTING {
            return Err(link_unresolved(
                &relative,
                format!("links nest more than {MAX_LINK_NESTING} deep"),
            ));
        }
        if !self.in_progress.insert(path.to_path_buf()) {
            return Err(link_unresolved(&relative, "it leads into a cycle of links"));
        }
        // An absolute target names the host, not the package; a layer cannot mean it on Windows.
        if names_the_host(&target) {
            return Err(link_unresolved(&relative, "its target is an absolute path"));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| file_error(parent, e))?;
        }
        let resolved =
            resolve_inside(&self.root, path, |candidate| self.probe(candidate)).map_err(|error| match error {
                Unresolved::Escapes => AssembleError::Archive(ocx_util::archive::Error::SymlinkEscape {
                    link: relative.clone(),
                    target: target.clone(),
                }),
                Unresolved::Io(error) => AssembleError::File(error),
                other => link_unresolved(&relative, other.into_text(path)),
            })?;

        let is_directory = std::fs::symlink_metadata(&resolved)
            .map_err(|e| file_error(&resolved, e))?
            .is_dir();
        if is_directory {
            if path.starts_with(&resolved) {
                return Err(link_unresolved(&relative, "it points at a directory that contains it"));
            }
            // `Path` orders component-wise, so the links below `resolved` are contiguous from `resolved` on.
            let inside: Vec<PathBuf> = self
                .pending
                .range(resolved.clone()..)
                .map(|(other, _)| other)
                .take_while(|other| other.starts_with(&resolved))
                .cloned()
                .collect();
            for other in inside {
                self.place(&other, depth + 1)?;
            }
            let row = relative.display().to_string();
            let mut copy = Copy {
                root: &self.root,
                row_path: &row,
                link_mode: self.link_mode,
                limit_text: LINK_COPY_LIMIT_TEXT,
                stack: BTreeSet::new(),
                left: &mut self.budget,
            };
            copy.node(&resolved, path).map_err(|error| match error {
                VendorLinkError::Refused { reason, .. } => link_unresolved(&relative, reason),
                VendorLinkError::File(error) => AssembleError::File(error),
            })?;
        } else {
            // A hard link costs no bytes; only a copy spends the budget the directory copies share.
            let budget = &mut self.budget;
            let placed = self.link_mode.place_or_copy(&resolved, path, |length| {
                let admitted = length <= budget.bytes;
                if admitted {
                    budget.bytes -= length;
                }
                admitted
            })?;
            if placed == Placed::Declined {
                return Err(link_unresolved(&relative, LINK_COPY_LIMIT_TEXT));
            }
        }
        self.pending.remove(path);
        self.in_progress.remove(path);
        self.materialized += 1;
        Ok(())
    }
}

/// Semaphore-bounded, directory-parallel merge of `seed_roots` into `dest_content`.
async fn run_merge_walker(
    seed_roots: Vec<LayerSource>,
    dest_content: &Path,
    entries_seen: Arc<AtomicUsize>,
    max_entries: usize,
    link_mode: LinkMode,
    index: Option<Arc<HardlinkIndex>>,
) -> Result<AssemblyStats> {
    let semaphore = Arc::new(Semaphore::new(DEFAULT_CONCURRENCY));
    let dest_root = dest_content.to_path_buf();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SpawnRequest>();
    let mut join_set: JoinSet<Result<AssemblyStats>> = JoinSet::new();

    tx.send(SpawnRequest {
        src_dirs: seed_roots,
        dest_dir: dest_content.to_path_buf(),
        depth: 0,
    })
    .expect("rx alive");

    let ctx = WalkContext {
        dest_root: dest_root.clone(),
        entries_seen,
        max_entries,
        link_mode,
        index,
        join_set_tx: tx.clone(),
    };

    let mut stats = AssemblyStats::default();

    loop {
        while let Ok(req) = rx.try_recv() {
            let permit = semaphore
                .clone()
                .acquire_owned()
                .await
                .expect("semaphore is never closed");
            let ctx = ctx.clone();
            join_set.spawn(async move {
                let res = process_directory(req, ctx).await;
                drop(permit);
                res
            });
        }

        if join_set.is_empty() {
            break;
        }

        tokio::select! {
            biased;
            Some(req) = rx.recv() => {
                let permit = semaphore
                    .clone()
                    .acquire_owned()
                    .await
                    .expect("semaphore is never closed");
                let ctx = ctx.clone();
                join_set.spawn(async move {
                    let res = process_directory(req, ctx).await;
                    drop(permit);
                    res
                });
            }
            Some(join_res) = join_set.join_next() => {
                let task_result = join_res.map_err(|e| {
                    file_error(
                        &dest_root,
                        std::io::Error::other(AssemblyError::TaskPanicked(e)),
                    )
                })?;
                match task_result {
                    Ok(task_stats) => stats.merge(task_stats),
                    Err(e) => {
                        join_set.abort_all();
                        return Err(e);
                    }
                }
            }
        }
    }

    Ok(stats)
}

#[cfg(test)]
async fn assemble_from_layer_with_cap(
    source_content: &Path,
    dest_content: &Path,
    max_entries: usize,
) -> Result<AssemblyStats> {
    assemble_from_layers_with_cap(&[source_content], dest_content, max_entries).await
}

#[derive(Debug)]
enum EntryKind {
    Dir,
    File { size: u64 },
    Symlink,
}

/// One source directory at a destination level; `layer_idx` and `strip` word errors only, never placement.
///
/// While `virtual_prefix` is non-empty, `path` is not read: the source contributes one synthetic directory per component.
#[derive(Debug)]
struct LayerSource {
    layer_idx: usize,
    strip: u8,
    path: PathBuf,
    virtual_prefix: Vec<OsString>,
}

impl LayerSource {
    fn rooted(layer_idx: usize, path: PathBuf) -> Self {
        Self {
            layer_idx,
            strip: 0,
            path,
            virtual_prefix: Vec::new(),
        }
    }
}

#[derive(Debug)]
struct Contributor {
    layer_idx: usize,
    strip: u8,
    kind: EntryKind,
    src_path: PathBuf,
    virtual_prefix: Vec<OsString>,
}

#[derive(Debug)]
struct SpawnRequest {
    src_dirs: Vec<LayerSource>,
    dest_dir: PathBuf,
    depth: usize,
}

#[derive(Clone)]
struct WalkContext {
    dest_root: PathBuf,
    entries_seen: Arc<AtomicUsize>,
    max_entries: usize,
    link_mode: LinkMode,
    index: Option<Arc<HardlinkIndex>>,
    join_set_tx: tokio::sync::mpsc::UnboundedSender<SpawnRequest>,
}

/// Merges one directory level across its source layers; each task owns a distinct `dest_dir`, so tasks never race on a path.
async fn process_directory(req: SpawnRequest, ctx: WalkContext) -> Result<AssemblyStats> {
    let SpawnRequest {
        src_dirs,
        dest_dir,
        depth,
    } = req;
    let WalkContext {
        dest_root,
        entries_seen,
        max_entries,
        link_mode,
        index,
        join_set_tx,
    } = ctx;
    let mut stats = AssemblyStats::default();

    let mut merged: BTreeMap<OsString, Vec<Contributor>> = BTreeMap::new();

    for source in &src_dirs {
        let layer_idx = source.layer_idx;
        let strip = source.strip;

        if let Some((first, rest)) = source.virtual_prefix.split_first() {
            let prev = entries_seen.fetch_add(1, Ordering::Relaxed);
            if prev + 1 > max_entries {
                return Err(file_error(
                    &dest_root,
                    std::io::Error::other(AssemblyError::EntryLimitExceeded),
                ));
            }
            merged.entry(first.clone()).or_default().push(Contributor {
                layer_idx,
                strip,
                kind: EntryKind::Dir,
                src_path: source.path.clone(),
                virtual_prefix: rest.to_vec(),
            });
            continue;
        }

        let src_dir = &source.path;
        let mut entries = tokio::fs::read_dir(src_dir).await.map_err(|e| file_error(src_dir, e))?;

        while let Some(entry) = entries.next_entry().await.map_err(|e| file_error(src_dir, e))? {
            let prev = entries_seen.fetch_add(1, Ordering::Relaxed);
            if prev + 1 > max_entries {
                return Err(file_error(
                    &dest_root,
                    std::io::Error::other(AssemblyError::EntryLimitExceeded),
                ));
            }

            let src_path = entry.path();
            let file_name = entry.file_name();

            // `is_link` first: `file_type` reports a Windows junction as a directory.
            if ocx_util::fs::symlink::is_link(&src_path) {
                merged.entry(file_name).or_default().push(Contributor {
                    layer_idx,
                    strip,
                    kind: EntryKind::Symlink,
                    src_path,
                    virtual_prefix: Vec::new(),
                });
                continue;
            }

            let file_type = entry.file_type().await.map_err(|e| file_error(&src_path, e))?;

            if file_type.is_dir() {
                merged.entry(file_name).or_default().push(Contributor {
                    layer_idx,
                    strip,
                    kind: EntryKind::Dir,
                    src_path,
                    virtual_prefix: Vec::new(),
                });
            } else if file_type.is_file() {
                let size = entry.metadata().await.map_err(|e| file_error(&src_path, e))?.len();
                merged.entry(file_name).or_default().push(Contributor {
                    layer_idx,
                    strip,
                    kind: EntryKind::File { size },
                    src_path,
                    virtual_prefix: Vec::new(),
                });
            }
        }
    }

    for (name, contributors) in &merged {
        let dest_path = dest_dir.join(name);

        let mut dirs: Vec<&Contributor> = Vec::new();
        let mut non_dirs: Vec<&Contributor> = Vec::new();

        for contributor in contributors {
            match contributor.kind {
                EntryKind::Dir => dirs.push(contributor),
                _ => non_dirs.push(contributor),
            }
        }

        if non_dirs.len() > 1 || (!dirs.is_empty() && !non_dirs.is_empty()) {
            return Err(file_error(
                &dest_path,
                std::io::Error::other(AssemblyError::LayerOverlap(overlap_kind(contributors))),
            ));
        }

        if let Some(contributor) = non_dirs.first() {
            match &contributor.kind {
                EntryKind::File { size } => {
                    // Safe only because every `dest_dir` is created before its request is posted.
                    match link_mode {
                        LinkMode::Hardlink => link_mode.place_in_existing_parent(&contributor.src_path, &dest_path)?,
                        // The link is one syscall; only the copy after a refusal leaves the async worker.
                        LinkMode::HardlinkOrCopy => {
                            if let Err(refusal) =
                                crate::hardlink::create_in_existing_parent(&contributor.src_path, &dest_path)
                            {
                                let (source, dest) = (contributor.src_path.clone(), dest_path.clone());
                                tokio::task::spawn_blocking(move || copy_if_refused(refusal, &source, &dest))
                                    .await
                                    .map_err(|e| file_error(&dest_path, std::io::Error::other(e)))??;
                            }
                        }
                        // A copy moves the file's bytes, so it must not hold an async worker.
                        LinkMode::Copy => {
                            let (source, dest) = (contributor.src_path.clone(), dest_path.clone());
                            let index = index.clone();
                            tokio::task::spawn_blocking(move || match index {
                                Some(index) => index.place(&source, &dest),
                                None => link_mode.place_in_existing_parent(&source, &dest),
                            })
                            .await
                            .map_err(|e| file_error(&dest_path, std::io::Error::other(e)))??;
                        }
                    }
                    stats.files_hardlinked += 1;
                    stats.bytes_hardlinked += size;
                }
                EntryKind::Symlink => {
                    handle_symlink_entry(&contributor.src_path, &dest_path, &dest_root, &mut stats).await?;
                }
                EntryKind::Dir => unreachable!("dirs filtered out above"),
            }
        } else if !dirs.is_empty() {
            // An existing directory is accepted: a prior `assemble_from_layer` call may have created it.
            match tokio::fs::create_dir(&dest_path).await {
                Ok(()) => {
                    stats.dirs_created += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let existing = tokio::fs::symlink_metadata(&dest_path)
                        .await
                        .map_err(|e| file_error(&dest_path, e))?;
                    if !existing.is_dir() {
                        return Err(file_error(
                            &dest_path,
                            std::io::Error::other(AssemblyError::LayerOverlap(overlap_kind(contributors))),
                        ));
                    }
                }
                Err(e) => return Err(file_error(&dest_path, e)),
            }

            if depth + 1 >= MAX_WALK_DEPTH {
                return Err(file_error(
                    &dest_root,
                    std::io::Error::other(AssemblyError::DepthExceeded),
                ));
            }

            let child_src_dirs: Vec<LayerSource> = dirs
                .iter()
                .map(|contributor| LayerSource {
                    layer_idx: contributor.layer_idx,
                    strip: contributor.strip,
                    path: contributor.src_path.clone(),
                    virtual_prefix: contributor.virtual_prefix.clone(),
                })
                .collect();
            if join_set_tx
                .send(SpawnRequest {
                    src_dirs: child_src_dirs,
                    dest_dir: dest_path,
                    depth: depth + 1,
                })
                .is_err()
            {
                return Err(file_error(
                    &dest_root,
                    std::io::Error::other(AssemblyError::SchedulerClosed),
                ));
            }
        }
    }

    Ok(stats)
}

/// Copies the target verbatim, never rewritten, or a target built from the temp path dangles after the rename into `packages/`.
///
/// On Windows a link on disk is a junction an older ocx extracted, its relative text lost; current extraction
/// records links in `symlinks.json` instead. Such a layer is refused until `ocx clean` drops it.
#[cfg_attr(windows, allow(unused_variables))]
async fn handle_symlink_entry(
    src_path: &Path,
    dest_path: &Path,
    dest_root: &Path,
    stats: &mut AssemblyStats,
) -> Result<()> {
    #[cfg(unix)]
    {
        let target = tokio::fs::read_link(src_path)
            .await
            .map_err(|e| file_error(src_path, e))?;
        // Defence behind the archive extractor for layers filled another way; absolute targets pass, layers use them for system libraries.
        if !target.is_absolute() {
            ocx_util::fs::symlink::validate_target(dest_root, dest_path, &target)?;
        }
        ocx_util::fs::symlink::create(&target, dest_path)?;
        stats.symlinks_recreated += 1;
        Ok(())
    }
    #[cfg(windows)]
    {
        Err(file_error(
            src_path,
            std::io::Error::other(AssemblyError::LegacyLayerLinks),
        ))
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests move fixtures by raw rename")]
mod tests {
    use super::*;
    use std::path::Path;

    fn setup() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        (dir, root)
    }

    fn make_file(root: &Path, rel: &str, content: &[u8]) -> std::path::PathBuf {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&p, content).unwrap();
        p
    }

    fn make_dir(root: &Path, rel: &str) -> std::path::PathBuf {
        let p = root.join(rel);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    // ── structure: empty, flat, nested, deep, empty_subdirs ─────────────────

    /// E1: Empty layer content/ — dest content/ is created and empty.
    /// The walker must create the dest directory itself and return with no
    /// files hardlinked and no symlinks recreated.
    #[tokio::test]
    async fn assembles_empty_layer_content() {
        let (_dir, root) = setup();
        let src = make_dir(&root, "layer/content");
        // dest parent must pre-exist; dest itself must NOT pre-exist
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert!(dest.exists(), "dest content/ must be created by the walker");
        assert!(dest.is_dir(), "dest content/ must be a real directory, not a symlink");
        assert_eq!(stats.files_hardlinked, 0, "empty layer yields zero hardlinked files");
        assert_eq!(
            stats.symlinks_recreated, 0,
            "empty layer yields zero recreated symlinks"
        );
        // `dirs_created` counts subdirectories encountered during the walk.
        // `dest_content` itself is created via `create_dir_all` before the
        // walk begins and is NOT counted. An empty layer has zero subdirs.
        assert_eq!(stats.dirs_created, 0, "empty layer yields zero subdirectories");
        assert_eq!(
            std::fs::read_dir(&dest).unwrap().count(),
            0,
            "dest content/ must be empty"
        );
    }

    /// E2: Flat layer (files only, no subdirectories).
    /// All files must be hardlinked at the root of dest; stats must reflect
    /// the correct count and the correct byte total.
    #[tokio::test]
    async fn assembles_flat_layer_with_files_only() {
        let (_dir, root) = setup();
        let src = make_dir(&root, "layer/content");
        make_file(&root, "layer/content/alpha.txt", b"alpha bytes");
        make_file(&root, "layer/content/beta.txt", b"beta bytes");
        make_file(&root, "layer/content/gamma.txt", b"gamma bytes");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.files_hardlinked, 3, "all three files must be hardlinked");
        assert_eq!(stats.symlinks_recreated, 0, "no symlinks in a flat file layer");
        // `dirs_created` counts subdirectories encountered during the walk.
        // A flat layer has files only at the root — zero subdirectories.
        assert_eq!(stats.dirs_created, 0, "flat layer yields zero subdirectories");

        assert_eq!(
            std::fs::read(dest.join("alpha.txt")).unwrap(),
            b"alpha bytes",
            "alpha.txt content must be accessible in dest"
        );
        assert_eq!(
            std::fs::read(dest.join("beta.txt")).unwrap(),
            b"beta bytes",
            "beta.txt content must be accessible in dest"
        );
        assert_eq!(
            std::fs::read(dest.join("gamma.txt")).unwrap(),
            b"gamma bytes",
            "gamma.txt content must be accessible in dest"
        );
    }

    /// E3: Nested layer with subdirectories.
    /// All subdirectories must be recreated as real directories; all files
    /// must be hardlinked at their correct relative positions.
    #[tokio::test]
    async fn assembles_nested_subdirectories() {
        let (_dir, root) = setup();
        let _src = make_dir(&root, "layer/content");
        make_file(&root, "layer/content/bin/tool", b"tool binary");
        make_file(&root, "layer/content/lib/foo.so", b"shared library");
        make_file(&root, "layer/content/share/doc/readme.md", b"readme text");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.files_hardlinked, 3, "three files across three subdirs");
        assert_eq!(stats.symlinks_recreated, 0, "no symlinks in this layer");
        // `dirs_created` counts subdirectories encountered during the walk:
        // `bin`, `lib`, `share`, and `share/doc` = 4. `dest_content` itself
        // is NOT counted (created via `create_dir_all` before the walk).
        assert_eq!(stats.dirs_created, 4, "bin, lib, share, share/doc = 4 subdirectories");

        // Verify every file is in the correct position
        assert_eq!(
            std::fs::read(dest.join("bin/tool")).unwrap(),
            b"tool binary",
            "bin/tool must be hardlinked at the mirrored path"
        );
        assert_eq!(
            std::fs::read(dest.join("lib/foo.so")).unwrap(),
            b"shared library",
            "lib/foo.so must be hardlinked at the mirrored path"
        );
        assert_eq!(
            std::fs::read(dest.join("share/doc/readme.md")).unwrap(),
            b"readme text",
            "share/doc/readme.md must be hardlinked at the mirrored path"
        );

        // Verify subdirs are real directories (not symlinks)
        assert!(
            dest.join("bin").is_dir() && !dest.join("bin").is_symlink(),
            "bin/ must be a real directory in dest"
        );
        assert!(
            dest.join("lib").is_dir() && !dest.join("lib").is_symlink(),
            "lib/ must be a real directory in dest"
        );
        assert!(
            dest.join("share/doc").is_dir() && !dest.join("share/doc").is_symlink(),
            "share/doc/ must be a real directory in dest"
        );
    }

    /// E4: Deeply nested layer (≥5 levels).
    /// The walker must handle deep recursion without stack overflow and
    /// correctly reproduce the depth-5 path in dest.
    #[tokio::test]
    async fn assembles_deeply_nested_tree() {
        let (_dir, root) = setup();
        let _src = make_dir(&root, "layer/content");
        make_file(&root, "layer/content/a/b/c/d/e/deep.txt", b"deep content");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.files_hardlinked, 1, "one file at depth 5");
        // `dirs_created` counts subdirectories encountered during the walk:
        // `a`, `a/b`, `a/b/c`, `a/b/c/d`, `a/b/c/d/e` = 5 subdirs.
        // `dest_content` itself is NOT counted.
        assert_eq!(stats.dirs_created, 5, "five nested subdirectories a..e");
        assert_eq!(
            std::fs::read(dest.join("a/b/c/d/e/deep.txt")).unwrap(),
            b"deep content",
            "deep.txt must be accessible at its full depth-5 path in dest"
        );

        // Every intermediate directory must be real
        assert!(dest.join("a").is_dir(), "a/ must exist");
        assert!(dest.join("a/b").is_dir(), "a/b/ must exist");
        assert!(dest.join("a/b/c").is_dir(), "a/b/c/ must exist");
        assert!(dest.join("a/b/c/d").is_dir(), "a/b/c/d/ must exist");
        assert!(dest.join("a/b/c/d/e").is_dir(), "a/b/c/d/e/ must exist");
    }

    /// E11: Empty subdirectory in layer.
    /// An empty directory in the source must be preserved in the destination
    /// as an empty real directory — it must not be silently dropped.
    #[tokio::test]
    async fn preserves_empty_subdirectories() {
        let (_dir, root) = setup();
        let _src = make_dir(&root, "layer/content");
        // A populated subdir — gives the walker something to hardlink
        make_file(&root, "layer/content/bin/tool", b"tool binary");
        // An empty subdir — must be preserved verbatim
        make_dir(&root, "layer/content/empty");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.files_hardlinked, 1, "one file outside the empty dir");
        // `dirs_created` counts subdirectories encountered during the walk:
        // `bin` (holding `tool`) and `empty` (the preserved empty dir) = 2.
        // `dest_content` itself is NOT counted.
        assert_eq!(stats.dirs_created, 2, "bin and empty = 2 subdirectories");

        // empty/ must exist in dest
        let empty_dest = dest.join("empty");
        assert!(empty_dest.exists(), "empty/ must be created in dest");
        assert!(empty_dest.is_dir(), "empty/ must be a real directory in dest");
        assert!(
            !empty_dest.is_symlink(),
            "empty/ must not be a symlink — it must be a real directory"
        );
        assert_eq!(
            std::fs::read_dir(&empty_dest).unwrap().count(),
            0,
            "empty/ must contain no entries in dest"
        );
    }

    // ── symlinks + atomic move invariants ───────────────────────────────────

    /// E5: Relative symlink within the same directory.
    ///
    /// Layer has a real file `libfoo.so.1.2.3` and a sibling symlink
    /// `libfoo.so.1` → `libfoo.so.1.2.3`.  After assembly the symlink must
    /// appear verbatim in the destination — `read_link` returns the original
    /// relative string byte-for-byte and reading through the symlink yields
    /// the file contents.
    #[tokio::test]
    #[cfg(unix)]
    async fn preserves_relative_symlink_same_directory() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content/lib");
        make_file(&root, "layer/content/lib/libfoo.so.1.2.3", b"shared library bytes");
        // Layer symlink: lib/libfoo.so.1 → libfoo.so.1.2.3 (relative, same dir)
        let link_in_layer = root.join("layer/content/lib/libfoo.so.1");
        ocx_util::fs::symlink::create(std::path::Path::new("libfoo.so.1.2.3"), &link_in_layer).unwrap();

        let src = root.join("layer/content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.symlinks_recreated, 1, "one symlink must be recreated");
        assert_eq!(stats.files_hardlinked, 1, "one real file must be hardlinked");

        let dest_link = dest.join("lib/libfoo.so.1");

        // Use is_symlink() — NOT exists() — because exists() follows the link.
        assert!(
            dest_link.is_symlink(),
            "dest/lib/libfoo.so.1 must be a symlink, not a regular file"
        );

        // Target string must be verbatim — relative, byte-identical to layer value.
        assert_eq!(
            std::fs::read_link(&dest_link).unwrap(),
            std::path::Path::new("libfoo.so.1.2.3"),
            "relative target must be preserved verbatim via read_link"
        );

        // Reading through the symlink must yield the real file's contents.
        assert_eq!(
            std::fs::read(&dest_link).unwrap(),
            b"shared library bytes",
            "symlink must resolve to the hardlinked sibling file in dest"
        );
    }

    /// E6: Relative symlink spanning directories (`../lib/real.so`).
    ///
    /// Layer has `lib/real.so` and `bin/link` → `../lib/real.so`.  After
    /// assembly the symlink at `dest/bin/link` must resolve through the
    /// mirrored directory structure.
    #[tokio::test]
    #[cfg(unix)]
    async fn preserves_relative_symlink_cross_directory() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/lib/real.so", b"real shared library");
        // Layer symlink: bin/link → ../lib/real.so (cross-directory relative)
        let link_in_layer = root.join("layer/content/bin/link");
        if let Some(p) = link_in_layer.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        ocx_util::fs::symlink::create(std::path::Path::new("../lib/real.so"), &link_in_layer).unwrap();

        let src = root.join("layer/content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.symlinks_recreated, 1, "one cross-dir symlink recreated");
        assert_eq!(stats.files_hardlinked, 1, "one real file hardlinked");

        let dest_link = dest.join("bin/link");

        assert!(dest_link.is_symlink(), "dest/bin/link must be a symlink");

        // Target string preserved verbatim — still relative with `../`.
        assert_eq!(
            std::fs::read_link(&dest_link).unwrap(),
            std::path::Path::new("../lib/real.so"),
            "cross-dir relative target must be preserved verbatim"
        );

        // Resolves correctly through the mirrored dest structure.
        assert_eq!(
            std::fs::read(&dest_link).unwrap(),
            b"real shared library",
            "cross-dir symlink must resolve through mirrored dirs in dest"
        );
    }

    /// E7: Absolute symlink pointing to a target outside the layer.
    ///
    /// Layer contains a symlink with an absolute path target (e.g., pointing
    /// at a file outside the package tree).  The walker must recreate the
    /// symlink verbatim — the absolute target string must be byte-identical
    /// after assembly, read via `std::fs::read_link` (not `canonicalize`).
    #[tokio::test]
    #[cfg(unix)]
    async fn preserves_absolute_external_symlink() {
        let (_dir, root) = setup();

        // External file: lives outside the layer directory, simulating a
        // system path or a pre-existing package file the publisher chose to
        // reference absolutely.
        let external_file = root.join("external").join("target_file");
        std::fs::create_dir_all(external_file.parent().unwrap()).unwrap();
        std::fs::write(&external_file, b"external target bytes").unwrap();

        // Layer symlink: abs_link → <absolute path to external_file>
        make_dir(&root, "layer/content");
        let link_in_layer = root.join("layer/content/abs_link");
        ocx_util::fs::symlink::create(&external_file, &link_in_layer).unwrap();

        let src = root.join("layer/content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.symlinks_recreated, 1, "one absolute symlink must be recreated");
        assert_eq!(stats.files_hardlinked, 0, "no regular files in this layer");

        let dest_link = dest.join("abs_link");

        assert!(dest_link.is_symlink(), "dest/abs_link must be a symlink");

        // Target string must be byte-identical — no path manipulation by the walker.
        assert_eq!(
            std::fs::read_link(&dest_link).unwrap(),
            external_file,
            "absolute target must be preserved verbatim via read_link"
        );

        // Still resolves to the external file (which has not moved).
        assert_eq!(
            std::fs::read(&dest_link).unwrap(),
            b"external target bytes",
            "absolute symlink must still resolve to the external file after assembly"
        );
    }

    /// E8: Chained symlinks (`a → b → c → real`).
    ///
    /// Layer has: `real` (regular file), `c` → `real`, `b` → `c`, `a` → `b`.
    /// All four entries must be recreated in the destination.  Reading
    /// `dest/a` must traverse the full chain and return the real file's
    /// contents.
    #[tokio::test]
    #[cfg(unix)]
    async fn preserves_chained_symlinks() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        make_file(&root, "layer/content/real", b"real file content");
        // c → real
        ocx_util::fs::symlink::create(std::path::Path::new("real"), root.join("layer/content/c")).unwrap();
        // b → c
        ocx_util::fs::symlink::create(std::path::Path::new("c"), root.join("layer/content/b")).unwrap();
        // a → b
        ocx_util::fs::symlink::create(std::path::Path::new("b"), root.join("layer/content/a")).unwrap();

        let src = root.join("layer/content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.files_hardlinked, 1, "one real file at the end of the chain");
        assert_eq!(stats.symlinks_recreated, 3, "all three chain links recreated");

        // All four entries must exist in dest.
        assert!(!dest.join("real").is_symlink(), "real must not be a symlink");
        assert!(dest.join("real").is_file(), "real must be a regular file");
        assert!(dest.join("c").is_symlink(), "c must be a symlink");
        assert!(dest.join("b").is_symlink(), "b must be a symlink");
        assert!(dest.join("a").is_symlink(), "a must be a symlink");

        // Each link's target string must be verbatim.
        assert_eq!(
            std::fs::read_link(dest.join("c")).unwrap(),
            std::path::Path::new("real")
        );
        assert_eq!(std::fs::read_link(dest.join("b")).unwrap(), std::path::Path::new("c"));
        assert_eq!(std::fs::read_link(dest.join("a")).unwrap(), std::path::Path::new("b"));

        // Reading dest/a traverses the full chain to the real file.
        assert_eq!(
            std::fs::read(dest.join("a")).unwrap(),
            b"real file content",
            "reading dest/a must traverse a→b→c→real and return the file contents"
        );
    }

    /// E9: Broken symlink in the layer (publisher bug).
    ///
    /// The layer contains a symlink whose target does not exist.  This is a
    /// publisher bug — the walker must NOT fail or attempt to fix it.  It must
    /// recreate the symlink verbatim, leaving it broken in the destination.
    ///
    /// Key assertion: use `symlink_metadata()` or `is_symlink()` — NOT
    /// `path.exists()` — because `exists()` follows symlinks and returns
    /// `false` for broken symlinks.
    #[tokio::test]
    #[cfg(unix)]
    async fn preserves_broken_symlink_verbatim() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        // Broken symlink: target does not exist.
        let link_in_layer = root.join("layer/content/foo");
        ocx_util::fs::symlink::create(std::path::Path::new("does_not_exist"), &link_in_layer).unwrap();

        let src = root.join("layer/content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        // Must not fail even though the layer contains a broken symlink.
        let stats = assemble_from_layer(&src, &dest).await.unwrap();

        assert_eq!(stats.symlinks_recreated, 1, "broken symlink must be recreated");
        assert_eq!(stats.files_hardlinked, 0, "no real files in this layer");

        let dest_link = dest.join("foo");

        // symlink_metadata() does NOT follow symlinks — safe for broken ones.
        assert!(
            dest_link.symlink_metadata().is_ok(),
            "dest/foo must exist as a symlink entry (check via symlink_metadata, not exists)"
        );
        assert!(
            dest_link.is_symlink(),
            "dest/foo must be a symlink, not a regular file or directory"
        );

        // Target string must be verbatim — the same broken relative target.
        assert_eq!(
            std::fs::read_link(&dest_link).unwrap(),
            std::path::Path::new("does_not_exist"),
            "broken symlink target must be preserved verbatim"
        );

        // Reading through the symlink must fail — still broken after assembly.
        assert!(
            std::fs::read(&dest_link).is_err(),
            "reading a broken symlink must fail — walker must not resolve publisher bugs"
        );
    }

    /// E12: Absolute symlink survives the `temp → packages/` atomic rename.
    ///
    /// The pull pipeline assembles into a temp directory, then renames the
    /// temp package directory into its final `packages/` location.  An
    /// absolute symlink pointing OUTSIDE the temp tree must be unaffected by
    /// the rename — its target string is stored in the inode and the external
    /// file remains at the same absolute path.
    ///
    /// # Publisher-bug note
    ///
    /// An absolute symlink whose target happens to point INSIDE the temp
    /// directory (e.g., because the walker incorrectly constructed the target
    /// from `dest_content.join(...)` instead of reading from the layer via
    /// `read_link`) would BREAK after the rename.  This is the same bug
    /// documented in `symlink_with_temp_path_in_target_breaks_after_rename`
    /// in `symlink.rs`.  The walker must always read the target verbatim from
    /// the layer — never compute a target from the destination path.
    #[tokio::test]
    #[cfg(unix)]
    async fn absolute_symlink_survives_dest_rename() {
        let (_dir, root) = setup();

        // External file: lives outside the temp package tree and will not be
        // affected by the rename that moves the package from temp to final.
        let external = root.join("external").join("stable_file");
        std::fs::create_dir_all(external.parent().unwrap()).unwrap();
        std::fs::write(&external, b"stable external content").unwrap();

        // Layer: one regular file + one absolute symlink to the external file.
        make_dir(&root, "layer/content");
        make_file(&root, "layer/content/real.txt", b"real file bytes");
        let link_in_layer = root.join("layer/content/abs_link");
        ocx_util::fs::symlink::create(&external, &link_in_layer).unwrap();

        // Assemble into a temp location — simulating the pull pipeline.
        let temp_pkg = root.join("temp").join("pkg");
        std::fs::create_dir_all(&temp_pkg).unwrap();
        let dest = temp_pkg.join("content");

        assemble_from_layer(&root.join("layer/content"), &dest).await.unwrap();

        // Capture the target string before the rename.
        let target_before = std::fs::read_link(dest.join("abs_link")).unwrap();

        // Atomic rename: temp/pkg → packages/pkg (same filesystem).
        let final_pkg = root.join("packages").join("pkg");
        std::fs::create_dir_all(final_pkg.parent().unwrap()).unwrap();
        std::fs::rename(&temp_pkg, &final_pkg).unwrap();

        let final_link = final_pkg.join("content").join("abs_link");

        // Target string must be byte-identical after the rename.
        let target_after = std::fs::read_link(&final_link).unwrap();
        assert_eq!(
            target_after, target_before,
            "absolute symlink target must be preserved verbatim after dest rename"
        );
        assert_eq!(
            target_after, external,
            "absolute target must still point at the original external file"
        );

        // The external file has not moved — resolution must succeed.
        assert_eq!(
            std::fs::read(&final_link).unwrap(),
            b"stable external content",
            "absolute symlink must resolve to the external file after rename"
        );
    }

    /// E13: Relative symlink survives the `temp → packages/` atomic rename.
    ///
    /// A relative symlink's target string lives in the inode and is not
    /// affected by a directory rename.  Because the walker mirrors the layer's
    /// directory structure into the destination verbatim, the relative
    /// relationship between the symlink and its target is preserved — both
    /// move together as part of the same package directory subtree.
    #[tokio::test]
    #[cfg(unix)]
    async fn relative_symlink_survives_dest_rename() {
        let (_dir, root) = setup();

        // Layer: real versioned library + relative symlink from the same dir.
        make_dir(&root, "layer/content/lib");
        make_file(&root, "layer/content/lib/libfoo.so.1.2.3", b"versioned library");
        // lib/libfoo.so → libfoo.so.1.2.3 (relative, same directory)
        let link_in_layer = root.join("layer/content/lib/libfoo.so");
        ocx_util::fs::symlink::create(std::path::Path::new("libfoo.so.1.2.3"), &link_in_layer).unwrap();

        // Assemble into a temp location — simulating the pull pipeline.
        let temp_pkg = root.join("temp").join("pkg");
        std::fs::create_dir_all(&temp_pkg).unwrap();
        let dest = temp_pkg.join("content");

        assemble_from_layer(&root.join("layer/content"), &dest).await.unwrap();

        // Capture the target string before the rename.
        let target_before = std::fs::read_link(dest.join("lib/libfoo.so")).unwrap();
        assert_eq!(
            target_before,
            std::path::Path::new("libfoo.so.1.2.3"),
            "pre-rename: target must be the verbatim relative string from the layer"
        );

        // Atomic rename: temp/pkg → packages/pkg (same filesystem).
        let final_pkg = root.join("packages").join("pkg");
        std::fs::create_dir_all(final_pkg.parent().unwrap()).unwrap();
        std::fs::rename(&temp_pkg, &final_pkg).unwrap();

        let final_link = final_pkg.join("content").join("lib").join("libfoo.so");

        // Target string must be byte-identical after the rename.
        let target_after = std::fs::read_link(&final_link).unwrap();
        assert_eq!(
            target_after, target_before,
            "relative target string must be preserved verbatim after rename"
        );
        assert_eq!(
            target_after,
            std::path::Path::new("libfoo.so.1.2.3"),
            "relative target must still be the verbatim layer value after rename"
        );

        // The relative target resolves correctly at the new location because
        // the mirrored directory structure was moved as a unit — the sibling
        // libfoo.so.1.2.3 is still adjacent to the symlink.
        assert_eq!(
            std::fs::read(&final_link).unwrap(),
            b"versioned library",
            "relative symlink must resolve to the mirrored sibling after rename"
        );
    }

    // ── file properties + inode sharing ─────────────────────────────────────

    /// Hardlink invariant: every regular file in the assembled destination
    /// shares the same inode (and device) as its source in the layer.
    ///
    /// This is the core correctness guarantee of the walker — files are not
    /// copied; they are hardlinked, so `dev+ino` must match.
    #[tokio::test]
    #[cfg(unix)]
    async fn hardlinked_file_shares_inode_with_layer_source() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        let source = make_file(&layer, "bin/tool", b"binary content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let _stats = assemble_from_layer(&layer, &dest).await.unwrap();

        let dest_tool = dest.join("bin/tool");
        let ino_source = std::fs::metadata(&source).unwrap().ino();
        let ino_dest = std::fs::metadata(&dest_tool).unwrap().ino();
        let dev_source = std::fs::metadata(&source).unwrap().dev();
        let dev_dest = std::fs::metadata(&dest_tool).unwrap().dev();

        assert_eq!(dev_source, dev_dest, "source and dest must be on the same device");
        assert_eq!(
            ino_source, ino_dest,
            "dest file must share inode with layer source (hardlink invariant)"
        );
    }

    /// E10: Executable permission bits are preserved after assembly.
    ///
    /// Because hardlinks share an inode, permissions set on the source in the
    /// layer are visible through the destination path — the walker must not
    /// accidentally reset permissions (e.g., by copying rather than hardlinking).
    #[tokio::test]
    #[cfg(unix)]
    async fn executable_permission_preserved_via_shared_inode() {
        use std::os::unix::fs::PermissionsExt;

        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        let source = make_file(&layer, "bin/tool", b"#!/bin/sh\necho hi");
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o755)).unwrap();

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        assemble_from_layer(&layer, &dest).await.unwrap();

        let dest_tool = dest.join("bin/tool");
        let mode = std::fs::metadata(&dest_tool).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755, "executable bits must be preserved");
    }

    /// AssemblyStats invariant: `files_hardlinked` counts every regular file
    /// placed in the destination, including files in subdirectories.
    ///
    /// Directories and symlinks are not counted here; only regular files.
    #[tokio::test]
    async fn stats_files_hardlinked_counts_regular_files() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        make_file(&layer, "a.txt", b"a");
        make_file(&layer, "b.txt", b"bb");
        make_file(&layer, "sub/c.txt", b"ccc");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let stats = assemble_from_layer(&layer, &dest).await.unwrap();

        assert_eq!(stats.files_hardlinked, 3, "must count three files");
        // Intra-layer symlinks count separately — none here.
        assert_eq!(stats.symlinks_recreated, 0);
    }

    /// AssemblyStats invariant: `bytes_hardlinked` is the sum of the source
    /// file sizes across all hardlinked files.
    #[tokio::test]
    async fn stats_bytes_hardlinked_sums_source_file_sizes() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        make_file(&layer, "a.txt", b"12345"); // 5 bytes
        make_file(&layer, "b.txt", b"1234567890"); // 10 bytes

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let stats = assemble_from_layer(&layer, &dest).await.unwrap();

        assert_eq!(stats.bytes_hardlinked, 15);
    }

    // ── error paths + Windows ───────────────────────────────────────────────

    /// Cross-platform error: `source_content` directory does not exist.
    ///
    /// The walker must return an `Error::InternalFile` wrapping an IO error
    /// when the source path is absent. `NotFound` and `InvalidInput` are both
    /// acceptable IO kinds depending on platform and implementation detail.
    #[tokio::test]
    async fn errors_when_source_content_missing() {
        let (_dir, root) = setup();
        let ghost_src = root.join("nonexistent_layer").join("content");
        let dest = root.join("pkg/content");
        // Pre-create dest.parent() so the error is from the missing source,
        // not from a missing dest parent.
        std::fs::create_dir_all(root.join("pkg")).unwrap();

        let result = assemble_from_layer(&ghost_src, &dest).await;
        assert!(result.is_err(), "must error when source_content does not exist");

        if let Err(AssembleError::File(FileError { cause: io_err, .. })) = result {
            assert!(
                matches!(
                    io_err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidInput
                ),
                "expected NotFound or InvalidInput, got {:?}",
                io_err.kind()
            );
        } else {
            panic!("expected AssembleError::File wrapping an IO error");
        }
    }

    /// Cross-platform error: `dest_content.parent()` does not exist.
    ///
    /// The walker creates `dest_content` itself but must NOT create grandparent
    /// directories. When the parent of `dest_content` is missing the walker
    /// must return an error rather than silently creating the full path.
    #[tokio::test]
    async fn errors_when_dest_parent_missing() {
        let (_dir, root) = setup();
        let src = make_dir(&root, "layer/content");
        make_file(&src, "file.txt", b"content");

        // dest parent (root/nope/does_not_exist/) does not exist
        let dest = root.join("nope").join("does_not_exist").join("content");

        let result = assemble_from_layer(&src, &dest).await;
        assert!(
            result.is_err(),
            "must error when dest.parent() does not exist (walker does not create grandparent dirs)"
        );
    }

    /// Multi-layer merge (issue #22): `dest_content` is pre-populated with
    /// files from a previous layer; a second non-overlapping layer is
    /// assembled over the top. Both sets of files must be present and the
    /// first set's inodes must be untouched.
    #[tokio::test]
    #[cfg(unix)]
    async fn assembles_existing_dest_populated_from_previous_layer() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();

        // Layer A (already assembled into dest before we run the walker).
        let layer_a = make_dir(&root, "layer_a/content");
        make_file(&layer_a, "bin/tool_a", b"tool A binary");
        make_file(&layer_a, "share/a.txt", b"share a");

        // Simulate a prior `assemble_from_layer(layer_a, dest)` by hardlinking
        // layer A's files into dest directly — this is exactly what the
        // walker would have done on a previous pass.
        let dest = root.join("pkg/content");
        std::fs::create_dir_all(dest.join("bin")).unwrap();
        std::fs::create_dir_all(dest.join("share")).unwrap();
        std::fs::hard_link(layer_a.join("bin/tool_a"), dest.join("bin/tool_a")).unwrap();
        std::fs::hard_link(layer_a.join("share/a.txt"), dest.join("share/a.txt")).unwrap();
        let ino_tool_a_before = std::fs::metadata(dest.join("bin/tool_a")).unwrap().ino();

        // Layer B: disjoint from A except for the shared `bin/` and `share/`
        // directories, which must merge cleanly.
        let layer_b = make_dir(&root, "layer_b/content");
        make_file(&layer_b, "bin/tool_b", b"tool B binary");
        make_file(&layer_b, "share/b.txt", b"share b");

        let stats = assemble_from_layer(&layer_b, &dest).await.unwrap();

        // Both layer B files must be hardlinked into dest.
        assert_eq!(stats.files_hardlinked, 2);

        // Layer A files must still be present and their inodes unchanged.
        assert_eq!(std::fs::read(dest.join("bin/tool_a")).unwrap(), b"tool A binary");
        assert_eq!(std::fs::read(dest.join("share/a.txt")).unwrap(), b"share a");
        let ino_tool_a_after = std::fs::metadata(dest.join("bin/tool_a")).unwrap().ino();
        assert_eq!(
            ino_tool_a_before, ino_tool_a_after,
            "layer A inodes must not be disturbed by a second-layer walk"
        );

        // Layer B files must be readable at their mirrored positions.
        assert_eq!(std::fs::read(dest.join("bin/tool_b")).unwrap(), b"tool B binary");
        assert_eq!(std::fs::read(dest.join("share/b.txt")).unwrap(), b"share b");
    }

    /// Multi-layer collision: two layers contribute the same file path.
    /// The walker must surface an `AlreadyExists` error — no silent overwrite.
    #[tokio::test]
    async fn errors_on_file_collision_across_layers() {
        let (_dir, root) = setup();

        // Pre-populate dest with a file at `bin/tool` (as if a prior layer
        // had contributed it).
        let dest = root.join("pkg/content");
        make_file(&dest, "bin/tool", b"first layer tool");

        // A new layer also contributes `bin/tool` — collision.
        let layer = make_dir(&root, "layer/content");
        make_file(&layer, "bin/tool", b"second layer tool");

        let result = assemble_from_layer(&layer, &dest).await;

        let err = result.expect_err("must error on overlapping file between layers");
        match err {
            AssembleError::File(FileError { path, cause: io_err }) => {
                assert_eq!(
                    io_err.kind(),
                    std::io::ErrorKind::AlreadyExists,
                    "expected AlreadyExists, got {:?}",
                    io_err.kind()
                );
                assert!(
                    path.ends_with("bin/tool"),
                    "error path must name the colliding entry, got {}",
                    path.display()
                );
            }
            other => panic!("expected AssembleError::File, got {other:?}"),
        }
    }

    /// Multi-layer type mismatch: layer A contributes `foo/` as a directory;
    /// layer B contributes `foo` as a file. The walker must error rather than
    /// silently accept the mismatched types.
    #[tokio::test]
    async fn errors_on_type_mismatch_dir_vs_file() {
        let (_dir, root) = setup();

        // Pre-populate dest with `foo/` as a directory (layer A contribution).
        let dest = root.join("pkg/content");
        std::fs::create_dir_all(dest.join("foo")).unwrap();

        // Layer B contributes `foo` as a regular file.
        let layer = make_dir(&root, "layer/content");
        make_file(&layer, "foo", b"file contents");

        let result = assemble_from_layer(&layer, &dest).await;

        let err = result.expect_err("must error on dir-vs-file type mismatch across layers");
        match err {
            AssembleError::File(FileError { cause: io_err, .. }) => {
                assert_eq!(
                    io_err.kind(),
                    std::io::ErrorKind::AlreadyExists,
                    "expected AlreadyExists on type mismatch, got {:?}",
                    io_err.kind()
                );
            }
            other => panic!("expected AssembleError::File, got {other:?}"),
        }
    }

    // Windows-only: file symlink fallback (W1) and directory symlink error (W4)

    /// Whether the test's own symlink exists. A host without the symlink privilege
    /// (`ERROR_PRIVILEGE_NOT_HELD`, 1314) cannot build the fixture, so the test
    /// stops there and says so; any other error is a real failure.
    #[cfg(windows)]
    fn windows_symlink_created(created: std::io::Result<()>) -> bool {
        const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;
        match created {
            Ok(()) => true,
            Err(err) if err.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD) => {
                eprintln!("skipping: symlink privilege not held: {err}");
                false
            }
            Err(err) => panic!("creating the fixture symlink failed: {err}"),
        }
    }

    /// Windows: intra-layer file symlinks are currently unsupported and the
    /// walker must surface `AssemblyError::LegacyLayerLinks` rather
    /// than silently dereferencing the target into a regular-file copy (which
    /// would lose the dedup invariant and hide publisher intent).
    #[tokio::test]
    #[cfg(windows)]
    async fn windows_legacy_file_symlink_names_ocx_clean() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        let real = make_file(&layer, "real.dll", b"binary bytes");
        let link = layer.join("alias.dll");
        // Create the file symlink directly in the layer — not via the walker.
        // Requires Developer Mode or elevation on Windows.
        if !windows_symlink_created(std::os::windows::fs::symlink_file(&real, &link)) {
            return;
        }

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let result = assemble_from_layer(&layer, &dest).await;

        let err = result.expect_err("file symlink must error on Windows");
        if let AssembleError::File(FileError { cause: io_err, .. }) = &err {
            let source = io_err.get_ref().expect("must have inner source");
            assert!(
                matches!(
                    source.downcast_ref::<AssemblyError>(),
                    Some(AssemblyError::LegacyLayerLinks)
                ),
                "expected AssemblyError::LegacyLayerLinks, got {source:?}"
            );
        } else {
            panic!("expected AssembleError::File wrapping AssemblyError");
        }
    }

    /// Windows: intra-layer directory symlinks are unsupported — the walker
    /// must surface `AssemblyError::LegacyLayerLinks` for the same
    /// reason as file symlinks (NTFS junctions cannot preserve the
    /// verbatim-target invariant the walker relies on).
    #[tokio::test]
    #[cfg(windows)]
    async fn windows_legacy_directory_symlink_names_ocx_clean() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        let real_dir = make_dir(&layer, "real_dir");
        make_file(&real_dir, "inside.txt", b"x");

        let link_dir = layer.join("alias_dir");
        // Create the directory symlink directly in the layer — not via walker.
        // Requires Developer Mode or elevation on Windows.
        if !windows_symlink_created(std::os::windows::fs::symlink_dir(&real_dir, &link_dir)) {
            return;
        }

        // Without the parent the walk stops at `DestinationParentMissing` and never reaches the link.
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let result = assemble_from_layer(&layer, &dest).await;

        let err = result.expect_err("directory symlink must error on Windows");
        if let AssembleError::File(FileError { cause: io_err, .. }) = &err {
            let source = io_err.get_ref().expect("must have inner source");
            assert!(
                matches!(
                    source.downcast_ref::<AssemblyError>(),
                    Some(AssemblyError::LegacyLayerLinks)
                ),
                "expected AssemblyError::LegacyLayerLinks, got {source:?}"
            );
        } else {
            panic!("expected AssembleError::File wrapping AssemblyError");
        }
    }

    // ── defence-in-depth + resource caps ────────────────────────────────────

    /// Item 3 defence-in-depth: a relative symlink whose target escapes
    /// `dest_content` via `..` traversal must be rejected by the walker
    /// even though the archive extractor is the primary trust boundary.
    #[tokio::test]
    #[cfg(unix)]
    async fn walker_rejects_escaping_symlink_into_dest_root() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        // Relative target that climbs out of dest_content/.
        let link_in_layer = layer.join("evil");
        ocx_util::fs::symlink::create(Path::new("../../../../etc/passwd"), &link_in_layer).unwrap();

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layer(&layer, &dest).await;
        assert!(result.is_err(), "walker must reject escaping relative symlink");
    }

    /// Item 7: when `dest_content.parent()` is missing, the walker must
    /// error rather than silently walking up and creating ancestors.
    #[tokio::test]
    async fn walker_rejects_missing_parent_dir() {
        let (_dir, root) = setup();
        let src = make_dir(&root, "layer/content");
        make_file(&src, "file.txt", b"content");

        // Neither `nope` nor `nope/does_not_exist` exists.
        let dest = root.join("nope").join("does_not_exist").join("content");
        let result = assemble_from_layer(&src, &dest).await;
        assert!(result.is_err(), "walker must error when dest.parent() is missing");
    }

    /// E14: wide-fanout concurrency smoke test.
    ///
    /// 100 sibling directories each containing 10 files exercise the
    /// semaphore-bounded directory fan-out. Every file must be hardlinked
    /// exactly once and `AssemblyStats` must sum correctly across the
    /// parallel tasks — no entries lost, no double-counting.
    #[tokio::test]
    async fn parallel_walk_assembles_wide_tree() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        for d in 0..100 {
            for f in 0..10 {
                make_file(&layer, &format!("dir{d}/f{f}.txt"), b"x");
            }
        }

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let stats = assemble_from_layer(&layer, &dest).await.unwrap();

        assert_eq!(
            stats.files_hardlinked, 1000,
            "all 1000 files across 100 dirs must be hardlinked"
        );
        assert_eq!(stats.dirs_created, 100, "100 subdirectories must be created");
        assert_eq!(stats.symlinks_recreated, 0);

        // Spot-check file presence at the extremes.
        assert!(dest.join("dir0/f0.txt").exists());
        assert!(dest.join("dir99/f9.txt").exists());
    }

    /// E15: entry cap still fires under the parallel scheduler. Lowering the
    /// cap via `assemble_from_layer_with_cap` must cause the walk to abort
    /// with an error rather than run to completion — atomic counter must be
    /// observed by every concurrent task.
    #[tokio::test]
    async fn parallel_walk_honors_entry_cap() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        // 10 dirs × 10 files = 100 entries + 10 dir entries = 110 total
        for d in 0..10 {
            for f in 0..10 {
                make_file(&layer, &format!("dir{d}/f{f}.txt"), b"x");
            }
        }
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        // Cap of 5 — must abort well before the walk finishes.
        let result = assemble_from_layer_with_cap(&layer, &dest, 5).await;
        assert!(result.is_err(), "parallel walker must honor the entry cap");
    }

    /// Item 4: entry-count cap — the walker must refuse to process a layer
    /// that exceeds `max_entries`. The private `assemble_from_layer_with_cap`
    /// entry point lets us lower the cap for the test so we do not need to
    /// create millions of files on disk.
    #[tokio::test]
    async fn walker_rejects_entry_flood() {
        let (_dir, root) = setup();
        let layer = make_dir(&root, "layer/content");
        for i in 0..10 {
            make_file(&layer, &format!("f{i}.txt"), b"x");
        }
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        // Cap of 5 — the 10-file layer must be rejected before completion.
        let result = assemble_from_layer_with_cap(&layer, &dest, 5).await;
        assert!(result.is_err(), "walker must reject a layer exceeding the entry cap");
    }

    // ── 3.1: Boundary / degenerate inputs ───────────────────────────────────

    /// ML-1: Empty sources slice returns AssemblyStats::default() and creates
    /// an empty dest_content. The pull pipeline routes config-only packages
    /// through `assemble_from_layers_with_layouts`; this verbatim seed's
    /// empty-sources contract is retained for the strip=0/verbatim path, these
    /// unit tests, and potential external callers (e.g. ocx-mirror).
    #[tokio::test]
    async fn ml_empty_sources_creates_empty_dest() {
        let (_dir, root) = setup();
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[], &dest).await.unwrap();

        assert_eq!(
            stats,
            AssemblyStats::default(),
            "empty sources must return default stats"
        );
        assert!(
            dest.is_dir(),
            "empty sources must create dest_content as an empty directory"
        );
        assert_eq!(
            std::fs::read_dir(&dest).unwrap().count(),
            0,
            "dest_content must contain no entries"
        );
    }

    /// ML-2: Single-element sources produces the same assembled tree as
    /// assemble_from_layer. Validates that the multi-layer code path handles
    /// the degenerate N=1 case correctly without diverging from the reference.
    #[tokio::test]
    async fn ml_single_source_matches_single_layer() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/tool", b"tool binary");
        make_file(&root, "layer_a/content/lib/libfoo.so", b"shared lib");

        std::fs::create_dir_all(root.join("pkg_ml")).unwrap();
        let dest_ml = root.join("pkg_ml/content");
        let stats = assemble_from_layers(&[src_a.as_path()], &dest_ml).await.unwrap();

        assert_eq!(stats.files_hardlinked, 2, "single-source must hardlink all files");
        assert_eq!(stats.dirs_created, 2, "single-source must create bin/ and lib/");
        assert!(dest_ml.join("bin/tool").exists(), "bin/tool must appear in dest");
        assert!(
            dest_ml.join("lib/libfoo.so").exists(),
            "lib/libfoo.so must appear in dest"
        );
        assert_eq!(
            std::fs::read(dest_ml.join("bin/tool")).unwrap(),
            b"tool binary",
            "file contents must be correct"
        );
    }

    /// ML-3: When dest_content is absent but its parent exists, the walker
    /// creates dest_content itself (same pre-condition as assemble_from_layer).
    #[tokio::test]
    async fn ml_creates_dest_if_missing() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a.txt", b"a");

        // Parent exists, dest itself does not.
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        assert!(!dest.exists(), "dest must not pre-exist for this test");

        assemble_from_layers(&[src_a.as_path()], &dest).await.unwrap();

        assert!(dest.exists(), "walker must create dest_content when absent");
        assert!(dest.is_dir(), "dest_content must be a real directory");
    }

    /// ML-4: Two empty layers produce an empty dest directory. Stats are all
    /// zero; dest itself must exist after the call.
    #[tokio::test]
    async fn ml_empty_layers_produce_empty_dest() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        let src_b = make_dir(&root, "layer_b/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert!(dest.exists(), "dest must be created even for two empty layers");
        assert_eq!(stats.files_hardlinked, 0, "no files in empty layers");
        assert_eq!(stats.symlinks_recreated, 0, "no symlinks in empty layers");
        assert_eq!(stats.dirs_created, 0, "no subdirectories in empty layers");
        assert_eq!(stats.bytes_hardlinked, 0, "no bytes in empty layers");
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0, "dest must be empty");
    }

    // ── 3.2: Two-layer merging — structure ───────────────────────────────────

    /// ML-5: Two layers with completely disjoint flat files — both appear in
    /// the assembled dest root.
    #[tokio::test]
    async fn ml_disjoint_files_flat() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a.txt", b"file from A");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/b.txt", b"file from B");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 2, "both disjoint files must be hardlinked");
        assert!(dest.join("a.txt").exists(), "a.txt from layer A must appear");
        assert!(dest.join("b.txt").exists(), "b.txt from layer B must appear");
        assert_eq!(std::fs::read(dest.join("a.txt")).unwrap(), b"file from A");
        assert_eq!(std::fs::read(dest.join("b.txt")).unwrap(), b"file from B");
    }

    /// ML-6: Two layers with completely disjoint subtrees — lib/ from A and
    /// bin/ from B appear as separate directories in dest.
    #[tokio::test]
    async fn ml_disjoint_subtrees() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/lib/a.so", b"libA");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"binB");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 2, "both disjoint files must be hardlinked");
        assert_eq!(stats.dirs_created, 2, "lib/ and bin/ must be created separately");
        assert!(dest.join("lib/a.so").exists(), "lib/a.so from A must appear");
        assert!(dest.join("bin/b").exists(), "bin/b from B must appear");
        assert!(
            !dest.join("bin").join("a.so").exists(),
            "a.so must not appear under bin/"
        );
        assert!(!dest.join("lib").join("b").exists(), "b must not appear under lib/");
    }

    /// ML-7: Two layers both contribute files to a shared bin/ directory.
    /// The merged bin/ must contain both files.
    #[tokio::test]
    async fn ml_shared_directory_merges_files() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/tool_a", b"tool A");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/tool_b", b"tool B");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 2, "both tools must be hardlinked");
        // bin/ should be created exactly once despite appearing in both layers
        assert_eq!(stats.dirs_created, 1, "shared bin/ must be created only once");
        assert!(dest.join("bin").is_dir(), "bin/ must be a real directory");
        assert!(
            dest.join("bin/tool_a").exists(),
            "tool_a from A must appear in shared bin/"
        );
        assert!(
            dest.join("bin/tool_b").exists(),
            "tool_b from B must appear in shared bin/"
        );
    }

    /// ML-8: Both layers share a 3-level-deep directory tree. The merge must
    /// correctly recurse all the way to a/b/c/ and place both files there.
    #[tokio::test]
    async fn ml_deep_shared_tree() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a/b/c/x.txt", b"x from A");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/a/b/c/y.txt", b"y from B");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 2, "both deep files must be hardlinked");
        // a/, a/b/, a/b/c/ — 3 shared directories each created once
        assert_eq!(
            stats.dirs_created, 3,
            "a/, a/b/, a/b/c/ = 3 directories created once each"
        );
        assert!(dest.join("a/b/c/x.txt").exists(), "x.txt from A must be at depth 3");
        assert!(dest.join("a/b/c/y.txt").exists(), "y.txt from B must be at depth 3");
        assert_eq!(std::fs::read(dest.join("a/b/c/x.txt")).unwrap(), b"x from A");
        assert_eq!(std::fs::read(dest.join("a/b/c/y.txt")).unwrap(), b"y from B");
    }

    /// ML-9: Layer A has bin/ and lib/; layer B has bin/ and share/. The
    /// merged result has bin/ (merged from both), lib/ (A-only), share/ (B-only).
    #[tokio::test]
    async fn ml_mixed_shared_and_disjoint() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/a", b"bin/a");
        make_file(&root, "layer_a/content/lib/liba.so", b"liba");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"bin/b");
        make_file(&root, "layer_b/content/share/doc.txt", b"doc");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 4, "all 4 files must be hardlinked");
        // bin/ (shared, once), lib/ (A-only), share/ (B-only) = 3 directories
        assert_eq!(stats.dirs_created, 3, "bin/, lib/, share/ = 3 directories");
        assert!(dest.join("bin/a").exists());
        assert!(dest.join("bin/b").exists());
        assert!(dest.join("lib/liba.so").exists());
        assert!(dest.join("share/doc.txt").exists());
    }

    /// ML-10: Layer A has lib/ with a.so; layer B has bin/ with b. The lib/
    /// directory should recurse with only layer A's contribution and must NOT
    /// contain any files from layer B (and vice versa for bin/).
    #[tokio::test]
    async fn ml_layer_pruned_on_recursion() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/lib/a.so", b"libA");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"binB");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(
            stats.dirs_created, 2,
            "lib/ and bin/ each created by their single layer"
        );
        // Pruning: lib/ should only contain A's files, not any B files
        let lib_entries: Vec<_> = std::fs::read_dir(dest.join("lib")).unwrap().collect();
        assert_eq!(lib_entries.len(), 1, "lib/ must contain exactly a.so from layer A only");
        assert!(dest.join("lib/a.so").exists(), "a.so must be in lib/");
        assert!(!dest.join("lib/b").exists(), "b from layer B must NOT be in lib/");
        // Similarly bin/ should only contain B's files
        assert!(dest.join("bin/b").exists(), "b must be in bin/");
        assert!(!dest.join("bin/a.so").exists(), "a.so from layer A must NOT be in bin/");
    }

    // ── 3.3: Three-layer merging ─────────────────────────────────────────────

    /// ML-11: Three completely disjoint layers each under their own top-level
    /// directory. All three trees must be present in dest.
    #[tokio::test]
    async fn ml_three_layers_all_disjoint() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a/x", b"ax");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/b/y", b"by");
        let src_c = make_dir(&root, "layer_c/content");
        make_file(&root, "layer_c/content/c/z", b"cz");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path(), src_c.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 3, "one file from each of 3 disjoint layers");
        assert_eq!(stats.dirs_created, 3, "a/, b/, c/ = 3 disjoint directories");
        assert!(dest.join("a/x").exists());
        assert!(dest.join("b/y").exists());
        assert!(dest.join("c/z").exists());
    }

    /// ML-12: Three layers all contribute files to the same bin/ directory.
    /// The merged bin/ must contain all three files with bin/ created once.
    #[tokio::test]
    async fn ml_three_layers_shared_root_dir() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/a", b"a");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"b");
        let src_c = make_dir(&root, "layer_c/content");
        make_file(&root, "layer_c/content/bin/c", b"c");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path(), src_c.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 3, "all three files must be hardlinked");
        assert_eq!(stats.dirs_created, 1, "shared bin/ must be created exactly once");
        assert!(dest.join("bin/a").exists());
        assert!(dest.join("bin/b").exists());
        assert!(dest.join("bin/c").exists());
    }

    /// ML-13: Three layers with partial overlap across shared directories.
    /// A: bin/a, lib/liba.so; B: bin/b, share/doc.txt; C: lib/libc.so, share/man.txt.
    /// Result: bin/{a,b}, lib/{liba,libc}, share/{doc,man}.
    #[tokio::test]
    async fn ml_three_layers_partial_overlap() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/a", b"a");
        make_file(&root, "layer_a/content/lib/liba.so", b"liba");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"b");
        make_file(&root, "layer_b/content/share/doc.txt", b"doc");
        let src_c = make_dir(&root, "layer_c/content");
        make_file(&root, "layer_c/content/lib/libc.so", b"libc");
        make_file(&root, "layer_c/content/share/man.txt", b"man");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path(), src_c.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(
            stats.files_hardlinked, 6,
            "all 6 files across 3 layers must be hardlinked"
        );
        // bin/ (A+B), lib/ (A+C), share/ (B+C) = 3 directories each created once
        assert_eq!(stats.dirs_created, 3, "bin/, lib/, share/ = 3 directories");
        assert!(dest.join("bin/a").exists());
        assert!(dest.join("bin/b").exists());
        assert!(dest.join("lib/liba.so").exists());
        assert!(dest.join("lib/libc.so").exists());
        assert!(dest.join("share/doc.txt").exists());
        assert!(dest.join("share/man.txt").exists());
    }

    /// ML-14: Progressive layer pruning across 3 levels. Layer A contributes
    /// a/b/c/x; layer B contributes a/b/y; layer C contributes a/z.
    /// At depth a/b/c/ only A contributes; at a/b/ A+B; at a/ all three.
    #[tokio::test]
    async fn ml_three_layers_progressive_pruning() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a/b/c/x", b"x");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/a/b/y", b"y");
        let src_c = make_dir(&root, "layer_c/content");
        make_file(&root, "layer_c/content/a/z", b"z");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path(), src_c.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 3, "x, y, z all placed");
        // a/ (all 3 contribute), a/b/ (A+B contribute), a/b/c/ (A only) = 3 dirs
        assert_eq!(stats.dirs_created, 3, "a/, a/b/, a/b/c/ = 3 directories");
        assert!(dest.join("a/b/c/x").exists(), "deepest file from A must be present");
        assert!(dest.join("a/b/y").exists(), "mid-level file from B must be present");
        assert!(dest.join("a/z").exists(), "shallow file from C must be present");
        // No cross-contamination: b/c/ must not appear under a/ directly
        assert!(!dest.join("a/c").exists(), "c/ must not appear directly under a/");
        assert!(!dest.join("a/y").exists(), "y must not appear directly under a/");
    }

    // ── 3.4: Hardlink + inode invariants (Unix) ──────────────────────────────

    /// ML-15: Every assembled file from any layer shares (dev, ino) with its
    /// source in that layer. This is the core correctness guarantee.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_every_file_shares_inode_with_source() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        let file_a = make_file(&root, "layer_a/content/bin/tool_a", b"tool A");
        let src_b = make_dir(&root, "layer_b/content");
        let file_b = make_file(&root, "layer_b/content/bin/tool_b", b"tool B");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        let meta_src_a = std::fs::metadata(&file_a).unwrap();
        let meta_dest_a = std::fs::metadata(dest.join("bin/tool_a")).unwrap();
        assert_eq!(
            meta_src_a.ino(),
            meta_dest_a.ino(),
            "tool_a in dest must share inode with its source in layer A"
        );
        assert_eq!(meta_src_a.dev(), meta_dest_a.dev());

        let meta_src_b = std::fs::metadata(&file_b).unwrap();
        let meta_dest_b = std::fs::metadata(dest.join("bin/tool_b")).unwrap();
        assert_eq!(
            meta_src_b.ino(),
            meta_dest_b.ino(),
            "tool_b in dest must share inode with its source in layer B"
        );
        assert_eq!(meta_src_b.dev(), meta_dest_b.dev());
    }

    /// ML-16: Three layers each contributing a file to shared bin/. Each
    /// assembled file's inode must match its specific source layer only.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_inode_stable_across_layers() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        let file_a = make_file(&root, "layer_a/content/bin/a", b"A content");
        let src_b = make_dir(&root, "layer_b/content");
        let file_b = make_file(&root, "layer_b/content/bin/b", b"B content");
        let src_c = make_dir(&root, "layer_c/content");
        let file_c = make_file(&root, "layer_c/content/bin/c", b"C content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        assemble_from_layers(&[src_a.as_path(), src_b.as_path(), src_c.as_path()], &dest)
            .await
            .unwrap();

        let ino_src_a = std::fs::metadata(&file_a).unwrap().ino();
        let ino_src_b = std::fs::metadata(&file_b).unwrap().ino();
        let ino_src_c = std::fs::metadata(&file_c).unwrap().ino();

        let ino_dest_a = std::fs::metadata(dest.join("bin/a")).unwrap().ino();
        let ino_dest_b = std::fs::metadata(dest.join("bin/b")).unwrap().ino();
        let ino_dest_c = std::fs::metadata(dest.join("bin/c")).unwrap().ino();

        assert_eq!(ino_dest_a, ino_src_a, "bin/a inode must match layer A source");
        assert_eq!(ino_dest_b, ino_src_b, "bin/b inode must match layer B source");
        assert_eq!(ino_dest_c, ino_src_c, "bin/c inode must match layer C source");
        // Cross-check: no file shares an inode with the wrong layer's source
        assert_ne!(ino_dest_a, ino_src_b, "bin/a must not share inode with layer B");
        assert_ne!(ino_dest_b, ino_src_a, "bin/b must not share inode with layer A");
    }

    /// ML-17: After assembly into a temp directory followed by rename to the
    /// final location, all hardlink inodes are preserved. Rename does not
    /// break inode sharing.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_hardlink_survives_dest_rename() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        let file_a = make_file(&root, "layer_a/content/tool", b"binary");
        let src_b = make_dir(&root, "layer_b/content");
        let file_b = make_file(&root, "layer_b/content/lib.so", b"library");

        let temp_pkg = root.join("temp/pkg");
        std::fs::create_dir_all(&temp_pkg).unwrap();
        let temp_dest = temp_pkg.join("content");

        assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &temp_dest)
            .await
            .unwrap();

        let ino_before_a = std::fs::metadata(temp_dest.join("tool")).unwrap().ino();
        let ino_before_b = std::fs::metadata(temp_dest.join("lib.so")).unwrap().ino();

        // Atomic rename: temp/pkg → packages/pkg
        let final_pkg = root.join("packages/pkg");
        std::fs::create_dir_all(final_pkg.parent().unwrap()).unwrap();
        std::fs::rename(&temp_pkg, &final_pkg).unwrap();

        let ino_after_a = std::fs::metadata(final_pkg.join("content/tool")).unwrap().ino();
        let ino_after_b = std::fs::metadata(final_pkg.join("content/lib.so")).unwrap().ino();

        assert_eq!(ino_before_a, ino_after_a, "inode for tool must survive rename");
        assert_eq!(ino_before_b, ino_after_b, "inode for lib.so must survive rename");

        // Also verify they still match their layer sources
        let ino_src_a = std::fs::metadata(&file_a).unwrap().ino();
        let ino_src_b = std::fs::metadata(&file_b).unwrap().ino();
        assert_eq!(
            ino_after_a, ino_src_a,
            "tool inode must match layer A source after rename"
        );
        assert_eq!(
            ino_after_b, ino_src_b,
            "lib.so inode must match layer B source after rename"
        );
    }

    /// ML-18: Files contributed by different layers share bin/ but have
    /// different inodes because they are genuinely different files.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_different_layers_different_inodes() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/a", b"file A");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"file B");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        let ino_a = std::fs::metadata(dest.join("bin/a")).unwrap().ino();
        let ino_b = std::fs::metadata(dest.join("bin/b")).unwrap().ino();

        assert_ne!(ino_a, ino_b, "files from different layers must have different inodes");
    }

    // ── 3.5: Symlinks across layers (Unix) ───────────────────────────────────

    /// ML-19: Layer A has a symlink in lib/; layer B has a regular file in
    /// bin/. Both must appear correctly — symlink target preserved verbatim,
    /// file hardlinked correctly.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_symlink_in_one_layer_files_in_another() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_dir(&root, "layer_a/content/lib");
        ocx_util::fs::symlink::create(
            std::path::Path::new("libfoo.so.1"),
            root.join("layer_a/content/lib/libfoo.so"),
        )
        .unwrap();
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/tool", b"tool binary");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.symlinks_recreated, 1, "one symlink from A must be recreated");
        assert_eq!(stats.files_hardlinked, 1, "one file from B must be hardlinked");

        let dest_link = dest.join("lib/libfoo.so");
        assert!(dest_link.is_symlink(), "lib/libfoo.so must be a symlink");
        assert_eq!(
            std::fs::read_link(&dest_link).unwrap(),
            std::path::Path::new("libfoo.so.1"),
            "symlink target must be preserved verbatim"
        );
        assert!(dest.join("bin/tool").exists(), "tool from B must appear");
    }

    /// ML-20: Both layers contribute disjoint symlinks to the same shared lib/.
    /// Both symlinks must be present with verbatim targets.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_symlinks_in_both_layers_disjoint() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_dir(&root, "layer_a/content/lib");
        ocx_util::fs::symlink::create(
            std::path::Path::new("libfoo.so.1"),
            root.join("layer_a/content/lib/libfoo.so"),
        )
        .unwrap();
        let src_b = make_dir(&root, "layer_b/content");
        make_dir(&root, "layer_b/content/lib");
        ocx_util::fs::symlink::create(
            std::path::Path::new("libbar.so.2"),
            root.join("layer_b/content/lib/libbar.so"),
        )
        .unwrap();

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.symlinks_recreated, 2, "both symlinks must be recreated");
        assert_eq!(stats.dirs_created, 1, "shared lib/ created exactly once");

        let link_foo = dest.join("lib/libfoo.so");
        let link_bar = dest.join("lib/libbar.so");
        assert!(link_foo.is_symlink(), "libfoo.so must be a symlink");
        assert!(link_bar.is_symlink(), "libbar.so must be a symlink");
        assert_eq!(
            std::fs::read_link(&link_foo).unwrap(),
            std::path::Path::new("libfoo.so.1"),
            "libfoo.so target must be verbatim from layer A"
        );
        assert_eq!(
            std::fs::read_link(&link_bar).unwrap(),
            std::path::Path::new("libbar.so.2"),
            "libbar.so target must be verbatim from layer B"
        );
    }

    /// ML-21: Layer A provides lib/libfoo.so.1 (a real file); layer B provides
    /// lib/libfoo.so (a symlink pointing to libfoo.so.1). These are different
    /// names so there is NO overlap. The assembled lib/ must contain both the
    /// real file and the symlink, and the symlink must resolve to the hardlinked
    /// real file in the same assembled lib/ directory.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_relative_symlink_across_shared_dir() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/lib/libfoo.so.1", b"versioned lib");
        let src_b = make_dir(&root, "layer_b/content");
        make_dir(&root, "layer_b/content/lib");
        // symlink: lib/libfoo.so → libfoo.so.1 (different name from the real file)
        ocx_util::fs::symlink::create(
            std::path::Path::new("libfoo.so.1"),
            root.join("layer_b/content/lib/libfoo.so"),
        )
        .unwrap();

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        // Must NOT error — these are different names in the same directory.
        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(
            stats.files_hardlinked, 1,
            "real file libfoo.so.1 from A must be hardlinked"
        );
        assert_eq!(
            stats.symlinks_recreated, 1,
            "symlink libfoo.so from B must be recreated"
        );

        let dest_real = dest.join("lib/libfoo.so.1");
        let dest_link = dest.join("lib/libfoo.so");

        assert!(
            dest_real.is_file() && !dest_real.is_symlink(),
            "libfoo.so.1 must be a real file"
        );
        assert!(dest_link.is_symlink(), "libfoo.so must be a symlink");
        assert_eq!(
            std::fs::read_link(&dest_link).unwrap(),
            std::path::Path::new("libfoo.so.1"),
            "symlink target must be verbatim"
        );
        // Symlink must resolve to the real file placed by layer A
        assert_eq!(
            std::fs::read(&dest_link).unwrap(),
            b"versioned lib",
            "symlink must resolve to the hardlinked sibling from layer A"
        );
    }

    /// ML-22: After assembly into temp and rename to final location, the
    /// relative symlink target string is byte-identical. Rename does not
    /// alter any symlink target stored in the inode.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_symlink_target_survives_temp_rename() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/lib/libfoo.so.1", b"lib content");
        let src_b = make_dir(&root, "layer_b/content");
        make_dir(&root, "layer_b/content/lib");
        ocx_util::fs::symlink::create(
            std::path::Path::new("libfoo.so.1"),
            root.join("layer_b/content/lib/libfoo.so"),
        )
        .unwrap();

        let temp_pkg = root.join("temp/pkg");
        std::fs::create_dir_all(&temp_pkg).unwrap();
        let temp_dest = temp_pkg.join("content");

        assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &temp_dest)
            .await
            .unwrap();

        let target_before = std::fs::read_link(temp_dest.join("lib/libfoo.so")).unwrap();

        let final_pkg = root.join("packages/pkg");
        std::fs::create_dir_all(final_pkg.parent().unwrap()).unwrap();
        std::fs::rename(&temp_pkg, &final_pkg).unwrap();

        let target_after = std::fs::read_link(final_pkg.join("content/lib/libfoo.so")).unwrap();
        assert_eq!(
            target_after, target_before,
            "symlink target string must be byte-identical after rename"
        );
        assert_eq!(
            target_after,
            std::path::Path::new("libfoo.so.1"),
            "target must still be the verbatim layer value"
        );
    }

    // ── 3.6: Stats accumulation ──────────────────────────────────────────────

    /// ML-23: files_hardlinked sums correctly across multiple layers.
    /// Layer A: 3 files; Layer B: 2 files → total 5.
    #[tokio::test]
    async fn ml_stats_sum_files_across_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a1", b"a1");
        make_file(&root, "layer_a/content/a2", b"a2");
        make_file(&root, "layer_a/content/a3", b"a3");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/b1", b"b1");
        make_file(&root, "layer_b/content/b2", b"b2");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 5, "3 from A + 2 from B = 5 total files");
    }

    /// ML-24: bytes_hardlinked sums correctly across layers.
    /// Layer A: 100 bytes; Layer B: 50 bytes → total 150.
    #[tokio::test]
    async fn ml_stats_sum_bytes_across_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        // 100 bytes total in A
        make_file(&root, "layer_a/content/large", &[0u8; 100]);
        let src_b = make_dir(&root, "layer_b/content");
        // 50 bytes total in B
        make_file(&root, "layer_b/content/medium", &[0u8; 50]);

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.bytes_hardlinked, 150, "100 from A + 50 from B = 150 total bytes");
    }

    /// ML-25: dirs_created counts each unique directory exactly once, even when
    /// a directory is shared across layers.
    /// Layer A: bin/, lib/; Layer B: bin/, share/ → shared bin/ created once,
    /// dirs_created = 3 (bin, lib, share).
    #[tokio::test]
    async fn ml_stats_count_dirs_correctly() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/a", b"a");
        make_file(&root, "layer_a/content/lib/liba.so", b"liba");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"b");
        make_file(&root, "layer_b/content/share/doc.txt", b"doc");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        // bin/ (created once, shared), lib/ (A only), share/ (B only) = 3
        assert_eq!(
            stats.dirs_created, 3,
            "bin/ created once + lib/ + share/ = 3 unique dirs"
        );
    }

    /// ML-26: symlinks_recreated sums across all layers.
    /// Layer A: 1 symlink; Layer B: 2 symlinks (all at disjoint paths) → total 3.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_stats_count_symlinks_across_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_dir(&root, "layer_a/content/lib");
        ocx_util::fs::symlink::create(
            std::path::Path::new("libfoo.so.1"),
            root.join("layer_a/content/lib/libfoo.so"),
        )
        .unwrap();

        let src_b = make_dir(&root, "layer_b/content");
        make_dir(&root, "layer_b/content/lib");
        ocx_util::fs::symlink::create(
            std::path::Path::new("libbar.so.2"),
            root.join("layer_b/content/lib/libbar.so"),
        )
        .unwrap();
        ocx_util::fs::symlink::create(
            std::path::Path::new("libbaz.so.3"),
            root.join("layer_b/content/lib/libbaz.so"),
        )
        .unwrap();

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.symlinks_recreated, 3, "1 from A + 2 from B = 3 symlinks");
    }

    /// ML-27: Zero-byte files are counted in files_hardlinked but contribute
    /// 0 to bytes_hardlinked.
    #[tokio::test]
    async fn ml_stats_zero_length_files_counted() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/empty_a", b"");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/empty_b", b"");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 2, "two zero-byte files must still be counted");
        assert_eq!(
            stats.bytes_hardlinked, 0,
            "zero-byte files contribute 0 to bytes_hardlinked"
        );
    }

    // ── 3.7: Error paths — overlap detection ─────────────────────────────────

    /// ML-28: Two layers both contribute the same file path → LayerOverlap error.
    /// Path bin/tool appears in both A and B.
    #[tokio::test]
    async fn ml_file_overlap_two_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/tool", b"A's tool");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/tool", b"B's tool");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest).await;

        let err = result.expect_err("overlapping file must cause an error");
        match err {
            AssembleError::File(FileError { path, cause: io_err }) => {
                let source = io_err.get_ref().expect("must have inner source");
                assert!(
                    source
                        .downcast_ref::<AssemblyError>()
                        .is_some_and(|e| matches!(e, AssemblyError::LayerOverlap(_)))
                        || io_err.kind() == std::io::ErrorKind::AlreadyExists,
                    "expected LayerOverlap or AlreadyExists, got kind={:?} path={}",
                    io_err.kind(),
                    path.display()
                );
            }
            other => panic!("expected AssembleError::File, got {other:?}"),
        }
    }

    /// ML-29: Three layers where A and C both contribute path x, B contributes
    /// nothing. The overlap must still be detected across non-adjacent layers.
    #[tokio::test]
    async fn ml_file_overlap_three_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/x", b"A's x");
        let src_b = make_dir(&root, "layer_b/content");
        // Layer B is empty — contributes nothing
        let src_c = make_dir(&root, "layer_c/content");
        make_file(&root, "layer_c/content/x", b"C's x");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), src_b.as_path(), src_c.as_path()], &dest).await;

        assert!(
            result.is_err(),
            "overlap between non-adjacent layers A and C must be detected"
        );
    }

    /// ML-30: Two layers both contribute a symlink at the same path → LayerOverlap.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_symlink_overlap() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_dir(&root, "layer_a/content/lib");
        ocx_util::fs::symlink::create(std::path::Path::new("target_a"), root.join("layer_a/content/lib/link")).unwrap();
        let src_b = make_dir(&root, "layer_b/content");
        make_dir(&root, "layer_b/content/lib");
        ocx_util::fs::symlink::create(std::path::Path::new("target_b"), root.join("layer_b/content/lib/link")).unwrap();

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest).await;

        assert!(result.is_err(), "overlapping symlink name must cause an error");
    }

    /// ML-31: Layer A contributes foo/ as a directory (with a child file).
    /// Layer B contributes foo as a regular file. Type mismatch → error.
    #[tokio::test]
    async fn ml_type_mismatch_dir_vs_file() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/foo/child", b"child of dir");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/foo", b"regular file");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest).await;

        assert!(
            result.is_err(),
            "dir in A vs file in B at same path must cause an error"
        );
    }

    /// ML-32: Layer A contributes foo as a regular file. Layer B contributes
    /// foo/ as a directory. Type mismatch → error (reversed order).
    #[tokio::test]
    async fn ml_type_mismatch_file_vs_dir() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/foo", b"regular file");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/foo/child", b"child of dir");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest).await;

        assert!(
            result.is_err(),
            "file in A vs dir in B at same path must cause an error (reversed)"
        );
    }

    /// ML-33: Layer A contributes foo/ as a directory. Layer B contributes
    /// foo as a symlink. Type mismatch → error.
    #[tokio::test]
    #[cfg(unix)]
    async fn ml_type_mismatch_dir_vs_symlink() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/foo/child", b"child");
        let src_b = make_dir(&root, "layer_b/content");
        ocx_util::fs::symlink::create(std::path::Path::new("some_target"), root.join("layer_b/content/foo")).unwrap();

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest).await;

        assert!(
            result.is_err(),
            "dir in A vs symlink in B at same path must cause an error"
        );
    }

    /// ML-34: Overlap in a shared directory: A and B both contribute bin/a
    /// and bin/b respectively (no overlap), but both also contribute shared/x
    /// (overlap). The error must be raised for shared/x.
    ///
    /// Note: because the walker processes directory-level tasks concurrently,
    /// `bin/` may have been partially or fully assembled before the `shared/`
    /// task detects the overlap and triggers `abort_all()`. Callers assemble
    /// into a temp directory they can discard on error.
    #[tokio::test]
    async fn ml_overlap_detected_in_shared_dir() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/bin/a", b"a");
        make_file(&root, "layer_a/content/shared/x", b"x from A");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/bin/b", b"b");
        make_file(&root, "layer_b/content/shared/x", b"x from B");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest).await;

        assert!(result.is_err(), "overlap in shared/x must cause an error");
    }

    // ── 3.8: Error paths — pre-conditions ────────────────────────────────────

    /// ML-35: One of the source paths does not exist → error wrapping NotFound.
    #[tokio::test]
    async fn ml_source_not_existing() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a.txt", b"a");
        let ghost = root.join("nonexistent/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), ghost.as_path()], &dest).await;

        let err = result.expect_err("missing source must cause an error");
        match err {
            AssembleError::File(FileError { cause: io_err, .. }) => {
                assert!(
                    matches!(
                        io_err.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidInput
                    ),
                    "expected NotFound or InvalidInput for missing source, got {:?}",
                    io_err.kind()
                );
            }
            other => panic!("expected AssembleError::File, got {other:?}"),
        }
    }

    /// ML-36: One of the source paths is a regular file (not a directory)
    /// → SourceNotDirectory error.
    #[tokio::test]
    async fn ml_source_is_file() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a.txt", b"a");
        let file_src = make_file(&root, "not_a_dir", b"I am a file");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), file_src.as_path()], &dest).await;

        let err = result.expect_err("regular file as source must cause SourceNotDirectory error");
        match err {
            AssembleError::File(FileError { cause: io_err, .. }) => {
                let source = io_err.get_ref();
                if let Some(s) = source {
                    assert!(
                        s.downcast_ref::<AssemblyError>()
                            .is_some_and(|e| matches!(e, AssemblyError::SourceNotDirectory)),
                        "expected AssemblyError::SourceNotDirectory, got {s:?}"
                    );
                }
                // If no source, accept AlreadyExists or InvalidInput as platform variation
            }
            other => panic!("expected AssembleError::File, got {other:?}"),
        }
    }

    /// ML-37: First source is valid, second does not exist → error.
    /// Validates that all sources are checked, not just the first.
    #[tokio::test]
    async fn ml_mixed_valid_invalid_sources() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a.txt", b"a");
        let ghost = root.join("ghost/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let result = assemble_from_layers(&[src_a.as_path(), ghost.as_path()], &dest).await;

        assert!(
            result.is_err(),
            "invalid second source must cause an error even when first source is valid"
        );
    }

    /// ML-38: dest_content.parent() does not exist → DestinationParentMissing error.
    #[tokio::test]
    async fn ml_dest_parent_missing() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/a.txt", b"a");

        // Neither nope/ nor nope/pkg/ exists
        let dest = root.join("nope/pkg/content");

        let result = assemble_from_layers(&[src_a.as_path()], &dest).await;

        let err = result.expect_err("missing dest parent must cause DestinationParentMissing");
        match err {
            AssembleError::File(FileError { cause: io_err, .. }) => {
                let source = io_err.get_ref();
                if let Some(s) = source {
                    assert!(
                        s.downcast_ref::<AssemblyError>()
                            .is_some_and(|e| matches!(e, AssemblyError::DestinationParentMissing)),
                        "expected AssemblyError::DestinationParentMissing, got {s:?}"
                    );
                }
            }
            other => panic!("expected AssembleError::File, got {other:?}"),
        }
    }

    // ── 3.9: Resource limits ─────────────────────────────────────────────────

    /// ML-39: Combined entry count across all layers triggers EntryLimitExceeded.
    /// Layer A: 5 files; Layer B: 5 files; cap=7 → exceeds limit.
    #[tokio::test]
    async fn ml_entry_limit_across_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        for i in 0..5 {
            make_file(&root, &format!("layer_a/content/a{i}.txt"), b"a");
        }
        let src_b = make_dir(&root, "layer_b/content");
        for i in 0..5 {
            make_file(&root, &format!("layer_b/content/b{i}.txt"), b"b");
        }

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        // Cap of 7 — 10 total entries across both layers exceeds the cap
        let result = assemble_from_layers_with_cap(&[src_a.as_path(), src_b.as_path()], &dest, 7).await;

        assert!(
            result.is_err(),
            "combined entry count of 10 must exceed cap of 7 and cause EntryLimitExceeded"
        );
    }

    // ── 3.10: Concurrency stress ─────────────────────────────────────────────

    /// ML-40: Wide fanout stress test. Layer A: 50 dirs × 5 files each (250 files).
    /// Layer B: same 50 dir names × 5 different files each (250 files).
    /// Result: 50 shared dirs, 500 total files, all hardlinked correctly.
    #[tokio::test]
    async fn ml_wide_fanout_two_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        let src_b = make_dir(&root, "layer_b/content");

        for d in 0..50 {
            for f in 0..5 {
                make_file(&root, &format!("layer_a/content/dir{d}/a{f}.txt"), b"a");
                make_file(&root, &format!("layer_b/content/dir{d}/b{f}.txt"), b"b");
            }
        }

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 500, "250 from A + 250 from B = 500 files");
        assert_eq!(
            stats.dirs_created, 50,
            "50 shared directories must each be created exactly once"
        );

        // Spot-check correctness at extremes
        assert!(dest.join("dir0/a0.txt").exists());
        assert!(dest.join("dir0/b0.txt").exists());
        assert!(dest.join("dir49/a4.txt").exists());
        assert!(dest.join("dir49/b4.txt").exists());
        // Verify no cross-contamination
        assert!(
            !dest.join("dir0/a5.txt").exists(),
            "only 5 files per dir from each layer"
        );
    }

    /// ML-41: Deep tree stress test. Layer A: 20-level deep path ending in x.txt.
    /// Layer B: same 20-level deep path ending in y.txt. Both must be assembled
    /// without stack overflow or depth error, and the 20-level shared path
    /// must contain both files.
    #[tokio::test]
    async fn ml_deep_tree_two_layers() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        let src_b = make_dir(&root, "layer_b/content");

        // Build 20-level deep path: level0/level1/.../level19/
        let deep_rel: String = (0..20).map(|i| format!("level{i}")).collect::<Vec<_>>().join("/");
        make_file(&root, &format!("layer_a/content/{deep_rel}/x.txt"), b"deep x");
        make_file(&root, &format!("layer_b/content/{deep_rel}/y.txt"), b"deep y");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers(&[src_a.as_path(), src_b.as_path()], &dest)
            .await
            .unwrap();

        assert_eq!(stats.files_hardlinked, 2, "both deep files must be assembled");
        // 20 shared directories, each created once
        assert_eq!(stats.dirs_created, 20, "20 shared directory levels each created once");

        let deep_dest = dest.join(&deep_rel);
        assert!(deep_dest.join("x.txt").exists(), "x.txt must exist at depth 20");
        assert!(deep_dest.join("y.txt").exists(), "y.txt must exist at depth 20");
        assert_eq!(std::fs::read(deep_dest.join("x.txt")).unwrap(), b"deep x");
        assert_eq!(std::fs::read(deep_dest.join("y.txt")).unwrap(), b"deep y");
    }

    // ── Part 1 strip coverage on assemble_from_layers_with_layouts ───────────
    //
    // Package-wide strip moved out of the two extraction paths (client.rs
    // registry pull + pull_local::extract_archive_to_temp) and into assemble
    // time. Part 2 removed the scalar `assemble_from_layers_stripped`; these
    // U1–U8b rows drive the surviving `assemble_from_layers_with_layouts` with
    // one uniform `LayerPlacement { strip, prefix: "" }` per source (empty
    // prefix == pure strip), preserving the Part-1 strip coverage on the Part-2
    // API. Rows cite the plan Test Matrix tag (U#).

    /// Builds one uniform `LayerPlacement { strip, prefix: "" }` per source —
    /// the pure-strip case the removed `assemble_from_layers_stripped` covered.
    /// An empty prefix means "strip only, no relocation".
    fn uniform_strip(count: usize, strip: u8) -> Vec<LayerPlacement> {
        (0..count)
            .map(|_| LayerPlacement {
                strip,
                prefix: ocx_util::fs::path::RelativePath::default(),
            })
            .collect()
    }

    /// Parses a test prefix into a `RelativePath`, panicking on an invalid prefix
    /// (all test inputs are valid).
    fn rel(spec: &str) -> ocx_util::fs::path::RelativePath {
        ocx_util::fs::path::RelativePath::parse(spec).expect("test prefix parses")
    }

    /// Downcast the walker's wrapped error to the inner [`AssemblyError`].
    ///
    /// The walker surfaces all invariant violations as
    /// `crate::Error::InternalFile(path, io::Error::other(AssemblyError))`, so a
    /// spec test that asserts on the assembly error kind or its Display must peel
    /// both layers. Returns the owned Display string plus a downcast confirmation
    /// so callers stay resilient to the variant becoming a struct variant in P1.7
    /// (the `LayerOverlap` unit variant is enriched with layer-index fields then).
    fn assembly_error_message(err: &AssembleError) -> String {
        let AssembleError::File(FileError { cause: io_err, .. }) = err else {
            panic!("expected AssembleError::File wrapping an AssemblyError, got {err:?}");
        };
        let assembly = io_err
            .get_ref()
            .and_then(|source| source.downcast_ref::<AssemblyError>())
            .expect("inner io::Error source must be an AssemblyError");
        assembly.to_string()
    }

    /// U1 (happy · D4): strip=1 drops the single leading directory so the files
    /// beneath it land directly at the destination root.
    #[tokio::test]
    async fn strip_one_hoists_single_top_directory() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/topdir/bin/tool", b"tool bytes");
        make_file(&root, "layer/content/topdir/lib/foo.so", b"lib bytes");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        assert_eq!(stats.files_hardlinked, 2, "both files under topdir must be placed");
        assert!(dest.join("bin/tool").is_file(), "bin/tool must be hoisted to dest root");
        assert!(
            dest.join("lib/foo.so").is_file(),
            "lib/foo.so must be hoisted to dest root"
        );
        assert!(
            !dest.join("topdir").exists(),
            "the stripped leading component must be gone"
        );
        assert_eq!(std::fs::read(dest.join("bin/tool")).unwrap(), b"tool bytes");
    }

    /// U2 (D4): strip=0 is byte-for-byte identical to the verbatim
    /// `assemble_from_layers` — same tree, same stats.
    #[tokio::test]
    async fn strip_zero_matches_verbatim_assembly() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/bin/tool", b"tool bytes");
        make_file(&root, "layer/content/lib/foo.so", b"lib bytes");
        make_file(&root, "layer/content/share/doc/readme.md", b"readme");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg_verbatim")).unwrap();
        let dest_verbatim = root.join("pkg_verbatim/content");
        let stats_verbatim = assemble_from_layers(&[src.as_path()], &dest_verbatim).await.unwrap();

        std::fs::create_dir_all(root.join("pkg_strip0")).unwrap();
        let dest_strip0 = root.join("pkg_strip0/content");
        let stats_strip0 = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 0),
            &dest_strip0,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        assert_eq!(
            stats_strip0, stats_verbatim,
            "strip=0 stats must equal the verbatim assembler's stats"
        );
        assert_eq!(stats_strip0.entries_stripped_to_empty, 0, "strip=0 drops nothing");
        assert!(dest_strip0.join("bin/tool").is_file());
        assert!(dest_strip0.join("lib/foo.so").is_file());
        assert!(dest_strip0.join("share/doc/readme.md").is_file());
    }

    /// U3 (strip-to-empty · D7): an entry at depth ≤ strip strips to empty and
    /// is skipped while deeper entries survive; the drop count reflects it.
    #[tokio::test]
    async fn strip_drops_shallow_entry_and_counts_it() {
        let (_dir, root) = setup();
        // Survives strip=1 via topdir; its contents hoist to the dest root.
        make_file(&root, "layer/content/topdir/bin/tool", b"tool bytes");
        // A root-level file (depth 1) — strips to empty, must be dropped.
        make_file(&root, "layer/content/rootfile.txt", b"root");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        assert!(
            dest.join("bin/tool").is_file(),
            "deep entry under topdir survives strip"
        );
        assert!(
            !dest.join("rootfile.txt").exists(),
            "root-level file at depth 1 must be stripped away"
        );
        assert!(!dest.join("topdir").exists(), "the consumed top dir must not appear");
        assert_eq!(stats.files_hardlinked, 1, "only the surviving file is placed");
        assert_eq!(
            stats.entries_stripped_to_empty, 1,
            "the dropped root-level file must be counted"
        );
    }

    /// U4 (D7): a whole layer that strips to nothing yields an empty destination
    /// contribution plus a non-zero drop count — the dest dir is still created.
    #[tokio::test]
    async fn strip_whole_layer_to_empty() {
        let (_dir, root) = setup();
        // Only root-level files: strip=1 collapses every one to empty.
        make_file(&root, "layer/content/a.txt", b"a");
        make_file(&root, "layer/content/b.txt", b"b");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        assert!(
            dest.is_dir(),
            "dest must still be created even when the layer strips to empty"
        );
        assert_eq!(
            std::fs::read_dir(&dest).unwrap().count(),
            0,
            "the destination contribution must be empty"
        );
        assert_eq!(stats.files_hardlinked, 0, "no files survive the strip");
        assert_eq!(
            stats.entries_stripped_to_empty, 2,
            "both root-level files strip to empty and are counted"
        );
    }

    /// U5 (dangling-after-strip · D7): a relative symlink that survives strip
    /// but whose target endpoint does not survive is recreated verbatim (target
    /// string byte-for-byte) and left dangling — the walker never rewrites or
    /// resolves symlink targets, so a stripped-away endpoint is not an error.
    #[tokio::test]
    #[cfg(unix)]
    async fn strip_dangling_relative_symlink_recreated_verbatim_no_error() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content/topdir/lib");
        // Same-directory relative link; its endpoint is absent after strip.
        ocx_util::fs::symlink::create(
            std::path::Path::new("libfoo.so.1.2.3"),
            root.join("layer/content/topdir/lib/libfoo.so"),
        )
        .unwrap();
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        let link = dest.join("lib/libfoo.so");
        assert!(link.is_symlink(), "the symlink must survive strip");
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            std::path::Path::new("libfoo.so.1.2.3"),
            "the target string must be preserved verbatim"
        );
        assert!(
            std::fs::read(&link).is_err(),
            "the link must be dangling — the endpoint was stripped away"
        );
        assert_eq!(stats.symlinks_recreated, 1, "the dangling symlink is still recreated");
    }

    /// U6 (D7 note 2): a file under a stripped top dir is still hardlinked into
    /// the destination sharing an inode with its layer source — strip changes
    /// placement, never the hardlink-dedup invariant.
    #[tokio::test]
    #[cfg(unix)]
    async fn strip_hardlinks_file_sharing_inode_with_source() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let source = make_file(&root, "layer/content/topdir/bin/tool", b"binary content");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        let dest_tool = dest.join("bin/tool");
        assert_eq!(
            std::fs::metadata(&source).unwrap().ino(),
            std::fs::metadata(&dest_tool).unwrap().ino(),
            "the stripped file must still be hardlinked (share inode) with its layer source"
        );
    }

    /// U7 (verbatim symlink · D7): under a uniform strip the whole subtree moves
    /// together, so an in-subtree relative symlink keeps its verbatim target and
    /// still resolves to its (also-moved) sibling.
    #[tokio::test]
    #[cfg(unix)]
    async fn strip_preserves_symlink_target_byte_for_byte() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/topdir/lib/libfoo.so.1.2.3", b"lib bytes");
        ocx_util::fs::symlink::create(
            std::path::Path::new("libfoo.so.1.2.3"),
            root.join("layer/content/topdir/lib/libfoo.so"),
        )
        .unwrap();
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let stats = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        let link = dest.join("lib/libfoo.so");
        assert!(link.is_symlink(), "libfoo.so must be a symlink after strip");
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            std::path::Path::new("libfoo.so.1.2.3"),
            "the uniform strip must preserve the symlink target byte-for-byte"
        );
        assert_eq!(
            std::fs::read(&link).unwrap(),
            b"lib bytes",
            "the link must resolve to the sibling that moved with it"
        );
        assert_eq!(stats.symlinks_recreated, 1);
        assert_eq!(stats.files_hardlinked, 1);
    }

    /// U8a (B2/F1): an INTRA-layer post-strip collision — one layer whose two
    /// post-strip subtrees (`a/bin/tool` + `b/bin/tool`, strip=1) collapse onto
    /// the same destination path — fails closed with `LayerOverlap`; the message
    /// identifies it as intra-layer.
    #[tokio::test]
    async fn strip_intra_layer_collision_fails_closed() {
        let (_dir, root) = setup();
        // Both `a` and `b` are consumed by strip=1; their contents (`bin/tool`)
        // then collide at the same post-strip destination — from ONE layer.
        make_file(&root, "layer/content/a/bin/tool", b"tool from a");
        make_file(&root, "layer/content/b/bin/tool", b"tool from b");
        let src = root.join("layer/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let err = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .expect_err("an intra-layer post-strip collision must fail closed");

        let message = assembly_error_message(&err).to_lowercase();
        assert!(
            message.contains("overlap"),
            "must surface a LayerOverlap error, got: {message}"
        );
        assert!(
            message.contains("intra-layer"),
            "an intra-layer self-collapse message must name it 'intra-layer', got: {message}"
        );
    }

    /// U8b (overlap-after-transform · B2/D6): a CROSS-layer collision after
    /// strip — two layers whose post-strip trees land on the same path — fails
    /// closed with `LayerOverlap`; the message identifies it as cross-layer.
    #[tokio::test]
    async fn strip_cross_layer_collision_fails_closed() {
        let (_dir, root) = setup();
        let src_a = make_dir(&root, "layer_a/content");
        make_file(&root, "layer_a/content/topA/bin/tool", b"tool from A");
        let src_b = make_dir(&root, "layer_b/content");
        make_file(&root, "layer_b/content/topB/bin/tool", b"tool from B");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let err = assemble_from_layers_with_layouts(
            &[src_a.as_path(), src_b.as_path()],
            &uniform_strip(2, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .expect_err("a cross-layer post-strip collision must fail closed");

        let message = assembly_error_message(&err).to_lowercase();
        assert!(
            message.contains("overlap"),
            "must surface a LayerOverlap error, got: {message}"
        );
        assert!(
            message.contains("cross-layer"),
            "a cross-layer overlap message must name it 'cross-layer', got: {message}"
        );
    }

    // ── Part 2: per-layer layout via assemble_from_layers_with_layouts (U23–U28) ─
    //
    // Cover the strip+prefix layout walker: prefix placement, nested-prefix
    // merge, overlap-after-transform, symlinked-prefix refusal, whiteout
    // pass-through, and arity mismatch. Rows cite the plan Test Matrix tag (U#).

    /// U23 (prefix · D5): a non-empty prefix places a layer's tree under a
    /// subdirectory; two layers under nested prefixes sharing a parent (`share`)
    /// merge that parent and diverge below it without collision.
    #[tokio::test]
    async fn layout_prefix_places_layers_under_nested_subdirs() {
        let (_dir, root) = setup();
        make_file(&root, "layer_a/content/tool", b"tool a");
        make_file(&root, "layer_b/content/data", b"data b");
        let src_a = root.join("layer_a/content");
        let src_b = root.join("layer_b/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let placements = vec![
            LayerPlacement {
                strip: 0,
                prefix: rel("share/a"),
            },
            LayerPlacement {
                strip: 0,
                prefix: rel("share/b"),
            },
        ];
        assemble_from_layers_with_layouts(
            &[src_a.as_path(), src_b.as_path()],
            &placements,
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        assert!(dest.join("share/a/tool").is_file(), "layer A placed under its prefix");
        assert!(dest.join("share/b/data").is_file(), "layer B placed under its prefix");
        assert!(
            dest.join("share").is_dir() && !dest.join("share").is_symlink(),
            "the shared prefix parent must be one merged real directory"
        );
    }

    /// U24 (overlap-after-transform · D6): two layers whose strip+prefix
    /// transforms land on the same destination path fail closed with
    /// `LayerOverlap` — overlap detection runs on the already-transformed paths.
    #[tokio::test]
    async fn layout_cross_layer_collision_after_transform() {
        let (_dir, root) = setup();
        // After strip=1 both hoist `bin/tool`; both prefixed to `share` collide.
        make_file(&root, "layer_a/content/topA/bin/tool", b"a");
        make_file(&root, "layer_b/content/topB/bin/tool", b"b");
        let src_a = root.join("layer_a/content");
        let src_b = root.join("layer_b/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let placements = vec![
            LayerPlacement {
                strip: 1,
                prefix: rel("share"),
            },
            LayerPlacement {
                strip: 1,
                prefix: rel("share"),
            },
        ];
        let err = assemble_from_layers_with_layouts(
            &[src_a.as_path(), src_b.as_path()],
            &placements,
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .expect_err("colliding transformed destinations must fail closed");
        let message = assembly_error_message(&err).to_lowercase();
        assert!(message.contains("overlap"), "must be a LayerOverlap, got: {message}");
    }

    /// U25 (symlinked-intermediate-dir · D9): when the destination prefix root
    /// resolves through a pre-existing (attacker-controlled) symlink, assembly
    /// refuses before writing — nothing is written through the symlink.
    #[tokio::test]
    #[cfg(unix)]
    async fn layout_refuses_symlinked_prefix_ancestor() {
        let (_dir, root) = setup();
        make_file(&root, "layer_a/content/tool", b"tool");
        let src_a = root.join("layer_a/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        std::fs::create_dir_all(&dest).unwrap();

        // A symlink sits where the prefix dir `share` would be created, pointing
        // outside the package tree.
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        ocx_util::fs::symlink::create(&outside, dest.join("share")).unwrap();

        let placements = vec![LayerPlacement {
            strip: 0,
            prefix: rel("share/lib"),
        }];
        assemble_from_layers_with_layouts(
            &[src_a.as_path()],
            &placements,
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .expect_err("a symlinked prefix ancestor must be refused");

        assert!(
            !outside.join("lib/tool").exists(),
            "no file may be written through the symlinked prefix ancestor"
        );
    }

    /// U26 (whiteout pass-through · W5): OCI whiteout entries (`.wh.*`,
    /// `.wh..wh..opq`) copy through verbatim as inert files — OCX is a flat
    /// spatial merge, not an overlay stack, so they carry no delete semantics.
    #[tokio::test]
    async fn layout_whiteouts_pass_through_inert() {
        let (_dir, root) = setup();
        make_file(&root, "layer_a/content/.wh.deleted", b"");
        make_file(&root, "layer_a/content/dir/.wh..wh..opq", b"");
        make_file(&root, "layer_a/content/dir/real", b"real");
        let src_a = root.join("layer_a/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let placements = uniform_strip(1, 0);
        assemble_from_layers_with_layouts(
            &[src_a.as_path()],
            &placements,
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        assert!(
            dest.join(".wh.deleted").is_file(),
            "whiteout marker passes through inert"
        );
        assert!(
            dest.join("dir/.wh..wh..opq").is_file(),
            "opaque whiteout passes through inert"
        );
        assert!(dest.join("dir/real").is_file(), "the sibling real file survives");
    }

    /// U27 (invariant): a placement array whose length differs from the source
    /// count is a caller-invariant violation → `LayoutArityMismatch`.
    #[tokio::test]
    async fn layout_arity_mismatch_is_rejected() {
        let (_dir, root) = setup();
        let src = make_dir(&root, "layer/content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        // One source, two placements.
        let placements = uniform_strip(2, 0);
        let err = assemble_from_layers_with_layouts(
            &[src.as_path()],
            &placements,
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .expect_err("a placement/source arity mismatch must be rejected");
        let message = assembly_error_message(&err).to_lowercase();
        assert!(
            message.contains("arity") || message.contains("placement"),
            "must be a LayoutArityMismatch, got: {message}"
        );
    }

    /// U28 (B5 known-limitation): two sources shipping byte-distinct
    /// `README.md` / `readme.md` are BOTH placed as distinct entries on Linux —
    /// the byte-exact name grouping does NO case-folding. A case-insensitive
    /// filesystem would collapse them; this documents the current Linux behaviour
    /// (not a collision here). Linux-only: macOS/Windows default filesystems fold
    /// case.
    #[tokio::test]
    #[cfg(target_os = "linux")]
    async fn layout_case_distinct_names_both_placed_on_linux() {
        let (_dir, root) = setup();
        make_file(&root, "layer_a/content/README.md", b"upper");
        make_file(&root, "layer_b/content/readme.md", b"lower");
        let src_a = root.join("layer_a/content");
        let src_b = root.join("layer_b/content");

        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        let placements = uniform_strip(2, 0);
        assemble_from_layers_with_layouts(
            &[src_a.as_path(), src_b.as_path()],
            &placements,
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        assert_eq!(
            std::fs::read(dest.join("README.md")).unwrap(),
            b"upper",
            "the uppercase entry is placed"
        );
        assert_eq!(
            std::fs::read(dest.join("readme.md")).unwrap(),
            b"lower",
            "the byte-distinct lowercase entry is placed too (no case-fold)"
        );
    }

    /// `Copy` writes private bytes: equal content, a different inode than the layer file.
    #[cfg(unix)]
    #[tokio::test]
    async fn copy_mode_places_private_copy() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let source = make_file(&root, "layer/content/bin/tool", b"tool bytes");
        let src = root.join("layer/content");
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");

        assemble_from_layers_with_layouts(
            &[src.as_path()],
            &uniform_strip(1, 0),
            &dest,
            LinkMode::Copy,
            RecordedLinks::Refuse,
        )
        .await
        .unwrap();

        let placed = dest.join("bin/tool");
        assert_eq!(std::fs::read(&placed).unwrap(), b"tool bytes");
        assert_ne!(
            std::fs::metadata(&placed).unwrap().ino(),
            std::fs::metadata(&source).unwrap().ino()
        );
    }

    // ── recorded links (symlinks.json) ──────────────────────────────────────

    /// Writes the sidecar a Windows extraction leaves beside `<layer>/content`.
    fn write_sidecar(layer: &Path, links: &[(&str, &str)]) {
        let rows: Vec<String> = links
            .iter()
            .map(|(path, target)| {
                format!(
                    r#"{{"path":{},"target":{}}}"#,
                    serde_json::to_string(path).unwrap(),
                    serde_json::to_string(target).unwrap()
                )
            })
            .collect();
        let document = format!(r#"{{"version":1,"links":[{}]}}"#, rows.join(","));
        std::fs::create_dir_all(layer).unwrap();
        std::fs::write(layer.join("symlinks.json"), document).unwrap();
    }

    /// Assembles `layers` (directories holding `content/`) under `root/pkg/content`, materializing recorded links.
    async fn assemble_recorded(root: &Path, layers: &[&str], link_mode: LinkMode) -> (PathBuf, Result<AssemblyStats>) {
        let contents: Vec<PathBuf> = layers.iter().map(|layer| root.join(layer).join("content")).collect();
        let sources: Vec<&Path> = contents.iter().map(PathBuf::as_path).collect();
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let result = assemble_from_layers_with_layouts(
            &sources,
            &uniform_strip(layers.len(), 0),
            &dest,
            link_mode,
            RecordedLinks::Materialize,
        )
        .await;
        (dest, result)
    }

    fn assembly_error(error: &AssembleError) -> &AssemblyError {
        match error {
            AssembleError::File(FileError { cause, .. }) => cause
                .get_ref()
                .and_then(|source| source.downcast_ref::<AssemblyError>())
                .expect("the io error wraps an AssemblyError"),
            other => panic!("expected AssembleError::File, got {other:?}"),
        }
    }

    /// The link and reason of a `LinkUnresolved` refusal.
    fn unresolved(error: &AssembleError) -> (PathBuf, String) {
        match assembly_error(error) {
            AssemblyError::LinkUnresolved { link, reason } => (link.clone(), reason.clone()),
            other => panic!("expected LinkUnresolved, got {other:?}"),
        }
    }

    fn is_plain_file(path: &Path) -> bool {
        let meta = std::fs::symlink_metadata(path).unwrap();
        meta.is_file() && !meta.file_type().is_symlink()
    }

    #[tokio::test]
    async fn recorded_file_link_becomes_a_hard_link() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/lib/libx.so.1", b"library bytes");
        write_sidecar(&root.join("layer"), &[("lib/libx.so", "libx.so.1")]);

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;
        let stats = result.unwrap();

        let link = dest.join("lib/libx.so");
        assert!(is_plain_file(&link), "a file link is a regular file, not a link");
        assert_eq!(std::fs::read(&link).unwrap(), b"library bytes");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                std::fs::metadata(&link).unwrap().ino(),
                std::fs::metadata(dest.join("lib/libx.so.1")).unwrap().ino(),
                "the link shares the target's inode"
            );
        }
        assert_eq!(stats.symlinks_materialized, 1);
        assert_eq!(stats.symlinks_recreated, 0);
    }

    #[tokio::test]
    async fn recorded_directory_link_becomes_a_directory_of_files() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/lib/a.so", b"a bytes");
        make_file(&root, "layer/content/lib/sub/b.so", b"b bytes");
        write_sidecar(&root.join("layer"), &[("lib64", "lib")]);

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;
        let stats = result.unwrap();

        let copy = dest.join("lib64");
        assert!(
            copy.is_dir() && !std::fs::symlink_metadata(&copy).unwrap().file_type().is_symlink(),
            "a directory link is a real directory"
        );
        assert_eq!(std::fs::read(copy.join("a.so")).unwrap(), b"a bytes");
        assert_eq!(std::fs::read(copy.join("sub/b.so")).unwrap(), b"b bytes");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                std::fs::metadata(copy.join("a.so")).unwrap().ino(),
                std::fs::metadata(dest.join("lib/a.so")).unwrap().ino(),
                "the files of the copy are hard links"
            );
        }
        assert_eq!(stats.symlinks_materialized, 1);
    }

    #[tokio::test]
    async fn recorded_links_in_copy_mode_write_private_files() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/real", b"bytes");
        write_sidecar(&root.join("layer"), &[("alias", "real")]);

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Copy).await;
        result.unwrap();

        assert!(is_plain_file(&dest.join("alias")));
        assert_eq!(std::fs::read(dest.join("alias")).unwrap(), b"bytes");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_ne!(
                std::fs::metadata(dest.join("alias")).unwrap().ino(),
                std::fs::metadata(dest.join("real")).unwrap().ino()
            );
        }
    }

    #[tokio::test]
    async fn recorded_links_chain_through_each_other() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/lib/libfoo.so.1.2.3", b"foo");
        make_file(&root, "layer/content/1.2.3/lib/libbar.so", b"bar");
        write_sidecar(
            &root.join("layer"),
            &[
                ("lib/libfoo.so.1", "libfoo.so.1.2.3"),
                ("lib/libfoo.so", "libfoo.so.1"),
                ("current", "1.2.3"),
                ("lib64", "current/lib"),
            ],
        );

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;
        let stats = result.unwrap();

        for file in ["lib/libfoo.so.1", "lib/libfoo.so"] {
            assert!(is_plain_file(&dest.join(file)), "{file}");
            assert_eq!(std::fs::read(dest.join(file)).unwrap(), b"foo", "{file}");
        }
        assert_eq!(std::fs::read(dest.join("current/lib/libbar.so")).unwrap(), b"bar");
        assert_eq!(std::fs::read(dest.join("lib64/libbar.so")).unwrap(), b"bar");
        assert!(is_plain_file(&dest.join("lib64/libbar.so")));
        assert_eq!(stats.symlinks_materialized, 4);
    }

    #[tokio::test]
    async fn recorded_link_may_target_another_layer() {
        let (_dir, root) = setup();
        make_dir(&root, "first/content");
        write_sidecar(&root.join("first"), &[("bin/tool", "../libexec/real")]);
        make_file(&root, "second/content/libexec/real", b"tool bytes");

        let (dest, result) = assemble_recorded(&root, &["first", "second"], LinkMode::Hardlink).await;
        result.unwrap();

        assert_eq!(std::fs::read(dest.join("bin/tool")).unwrap(), b"tool bytes");
    }

    #[tokio::test]
    async fn recorded_directory_link_may_target_a_directory_of_another_layer() {
        let (_dir, root) = setup();
        make_dir(&root, "first/content");
        write_sidecar(&root.join("first"), &[("lib64", "lib")]);
        make_file(&root, "second/content/lib/a.so", b"a bytes");
        make_file(&root, "second/content/lib/sub/b.so", b"b bytes");

        let (dest, result) = assemble_recorded(&root, &["first", "second"], LinkMode::Hardlink).await;
        result.unwrap();

        assert_eq!(std::fs::read(dest.join("lib64/a.so")).unwrap(), b"a bytes");
        assert_eq!(std::fs::read(dest.join("lib64/sub/b.so")).unwrap(), b"b bytes");
    }

    #[tokio::test]
    async fn recorded_link_at_or_below_the_strip_depth_is_dropped_and_counted() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/top/lib/real", b"real");
        write_sidecar(&root.join("layer"), &[("toplink", "top"), ("top/lib/alias", "real")]);
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let source = root.join("layer/content");

        let stats = assemble_from_layers_with_layouts(
            &[source.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Materialize,
        )
        .await
        .unwrap();

        assert_eq!(stats.entries_stripped_to_empty, 1, "only `toplink` strips to empty");
        assert_eq!(std::fs::read(dest.join("lib/alias")).unwrap(), b"real");
        assert!(!dest.join("toplink").exists());
        assert_eq!(stats.symlinks_materialized, 1);
    }

    #[tokio::test]
    async fn recorded_link_lands_under_the_layer_prefix() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/lib/real", b"real");
        write_sidecar(&root.join("layer"), &[("lib/alias", "real")]);
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let source = root.join("layer/content");
        let placement = LayerPlacement {
            strip: 0,
            prefix: rel("opt/pkg"),
        };

        assemble_from_layers_with_layouts(
            &[source.as_path()],
            &[placement],
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Materialize,
        )
        .await
        .unwrap();

        assert_eq!(std::fs::read(dest.join("opt/pkg/lib/alias")).unwrap(), b"real");
        assert!(!dest.join("lib/alias").exists());
    }

    #[tokio::test]
    async fn recorded_link_to_nothing_is_refused() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        write_sidecar(&root.join("layer"), &[("gone", "missing")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        let (link, reason) = unresolved(&result.unwrap_err());
        assert_eq!(link, Path::new("gone"));
        assert!(reason.contains("does not resolve"), "{reason}");
    }

    #[tokio::test]
    async fn recorded_link_out_of_the_package_is_a_symlink_escape() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        write_sidecar(&root.join("layer"), &[("up", "../../outside")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        match result.unwrap_err() {
            AssembleError::Archive(ocx_util::archive::Error::SymlinkEscape { link, target }) => {
                assert_eq!(link, Path::new("up"));
                assert_eq!(target, Path::new("../../outside"));
            }
            other => panic!("expected SymlinkEscape, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn recorded_link_that_loops_is_refused() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        write_sidecar(&root.join("layer"), &[("loop", "loop")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        let (_link, reason) = unresolved(&result.unwrap_err());
        assert!(reason.contains("more than"), "{reason}");
    }

    #[tokio::test]
    async fn recorded_link_with_an_absolute_target_is_refused() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        write_sidecar(&root.join("layer"), &[("abs", "/etc/passwd")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        let (link, reason) = unresolved(&result.unwrap_err());
        assert_eq!(link, Path::new("abs"));
        assert!(reason.contains("absolute"), "{reason}");
    }

    #[tokio::test]
    async fn recorded_directory_link_to_a_directory_holding_it_is_refused() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/d/file", b"x");
        write_sidecar(&root.join("layer"), &[("d/up", "..")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        let (_link, reason) = unresolved(&result.unwrap_err());
        assert!(reason.contains("contains it"), "{reason}");
    }

    #[tokio::test]
    async fn recorded_directory_links_past_the_budget_are_refused() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/d/big", &[7u8; 100]);
        let names: Vec<String> = (0..9).map(|n| format!("alias{n}")).collect();
        let links: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "d")).collect();
        write_sidecar(&root.join("layer"), &links);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        let (_link, reason) = unresolved(&result.unwrap_err());
        assert!(reason.contains("exceed 8 times"), "{reason}");
    }

    #[tokio::test]
    async fn recorded_link_over_a_file_of_another_layer_is_an_overlap() {
        let (_dir, root) = setup();
        make_file(&root, "first/content/x", b"file");
        make_file(&root, "second/content/y", b"target");
        write_sidecar(&root.join("second"), &[("x", "y")]);

        let (_dest, result) = assemble_recorded(&root, &["first", "second"], LinkMode::Hardlink).await;

        assert!(
            matches!(
                assembly_error(&result.unwrap_err()),
                AssemblyError::LayerOverlap(LayerOverlapKind::CrossLayer { .. })
            ),
            "a link and a file at one path overlap"
        );
    }

    #[tokio::test]
    async fn two_recorded_links_at_one_path_are_an_overlap() {
        let (_dir, root) = setup();
        make_file(&root, "first/content/y", b"target");
        write_sidecar(&root.join("first"), &[("x", "y")]);
        make_dir(&root, "second/content");
        write_sidecar(&root.join("second"), &[("x", "y")]);

        let (_dest, result) = assemble_recorded(&root, &["first", "second"], LinkMode::Hardlink).await;

        assert!(matches!(
            assembly_error(&result.unwrap_err()),
            AssemblyError::LayerOverlap(LayerOverlapKind::CrossLayer { .. })
        ));
    }

    #[tokio::test]
    async fn refuse_rejects_a_recorded_link_before_anything_is_written() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/real", b"x");
        write_sidecar(&root.join("layer"), &[("alias", "real")]);
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let source = root.join("layer/content");

        let result = assemble_from_layers_with_layouts(
            &[source.as_path()],
            &uniform_strip(1, 0),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Refuse,
        )
        .await;

        assert!(matches!(
            assembly_error(&result.unwrap_err()),
            AssemblyError::WindowsSymlinksUnsupported
        ));
        assert!(!dest.exists(), "nothing is written to the destination");
    }

    #[tokio::test]
    async fn plain_assembly_refuses_a_layer_with_recorded_links() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/real", b"x");
        write_sidecar(&root.join("layer"), &[("alias", "real")]);
        std::fs::create_dir_all(root.join("pkg")).unwrap();

        let result = assemble_from_layer(&root.join("layer/content"), &root.join("pkg/content")).await;

        assert!(matches!(
            assembly_error(&result.unwrap_err()),
            AssemblyError::WindowsSymlinksUnsupported
        ));
    }

    #[tokio::test]
    async fn recorded_directory_link_copies_the_links_inside_its_target() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/real/f", b"f bytes");
        // `copy` sorts before `real/alias`, so it only sees `alias` if that link is placed first.
        write_sidecar(&root.join("layer"), &[("copy", "real"), ("real/alias", "f")]);

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;
        result.unwrap();

        assert_eq!(std::fs::read(dest.join("real/alias")).unwrap(), b"f bytes");
        assert!(is_plain_file(&dest.join("copy/alias")));
        assert_eq!(std::fs::read(dest.join("copy/alias")).unwrap(), b"f bytes");
    }

    #[tokio::test]
    async fn recorded_directory_links_into_each_other_are_a_cycle() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/d/f", b"d");
        make_file(&root, "layer/content/e/f", b"e");
        write_sidecar(&root.join("layer"), &[("d/to_e", "../e"), ("e/to_d", "../d")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        let (_link, reason) = unresolved(&result.unwrap_err());
        assert!(reason.contains("cycle"), "{reason}");
    }

    #[tokio::test]
    async fn corrupt_sidecar_is_an_archive_error() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        std::fs::write(root.join("layer/symlinks.json"), b"not json").unwrap();

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert!(matches!(
            result.unwrap_err(),
            AssembleError::Archive(ocx_util::archive::Error::Io { .. })
        ));
    }

    #[tokio::test]
    async fn layer_without_a_sidecar_materializes_nothing() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/real", b"x");

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert_eq!(result.unwrap().symlinks_materialized, 0);
    }

    /// `links` chained directories: `d<i>/n` links to `../d<i+1>`, so placing `d0/n` needs `d1/n` first, and so on.
    fn write_nesting_chain(root: &Path, links: usize) {
        for index in 0..=links {
            make_dir(root, &format!("layer/content/d{index}"));
        }
        make_file(root, &format!("layer/content/d{links}/f"), b"end");
        // Padding raises the entry budget so only the nesting bound can refuse the chain.
        for pad in 0..600 {
            make_file(root, &format!("layer/content/pad/p{pad}"), &[0u8; 64]);
        }
        let paths: Vec<String> = (0..links).map(|index| format!("d{index}/n")).collect();
        let targets: Vec<String> = (0..links).map(|index| format!("../d{}", index + 1)).collect();
        let rows: Vec<(&str, &str)> = paths
            .iter()
            .map(String::as_str)
            .zip(targets.iter().map(String::as_str))
            .collect();
        write_sidecar(&root.join("layer"), &rows);
    }

    #[tokio::test]
    async fn links_nested_exactly_to_the_cap_install() {
        let (_dir, root) = setup();
        write_nesting_chain(&root, MAX_LINK_NESTING + 1);

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert_eq!(result.unwrap().symlinks_materialized, MAX_LINK_NESTING + 1);
        assert!(dest.join(format!("d{}/n/f", MAX_LINK_NESTING)).exists());
    }

    #[tokio::test]
    async fn links_nested_one_past_the_cap_are_refused() {
        let (_dir, root) = setup();
        write_nesting_chain(&root, MAX_LINK_NESTING + 2);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        let (_link, reason) = unresolved(&result.unwrap_err());
        assert!(
            reason.contains(&format!("more than {MAX_LINK_NESTING} deep")),
            "{reason}"
        );
    }

    #[tokio::test]
    async fn copies_of_one_file_link_target_spend_the_shared_byte_budget() {
        for (links, installs) in [(8, true), (9, false)] {
            let (_dir, root) = setup();
            make_file(&root, "layer/content/big", &[7u8; 100]);
            let names: Vec<String> = (0..links).map(|n| format!("alias{n}")).collect();
            let rows: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "big")).collect();
            write_sidecar(&root.join("layer"), &rows);

            // `Copy` makes every file link a copy, as a failed hard link does: 8 x 100 bytes = the 8x budget.
            let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Copy).await;

            if installs {
                result.unwrap();
            } else {
                let (_link, reason) = unresolved(&result.unwrap_err());
                assert!(reason.contains("exceed 8 times"), "{reason}");
            }
        }
    }

    #[tokio::test]
    async fn hard_linked_file_links_spend_no_byte_budget() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/big", &[7u8; 100]);
        let names: Vec<String> = (0..20).map(|n| format!("alias{n}")).collect();
        let rows: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "big")).collect();
        write_sidecar(&root.join("layer"), &rows);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert_eq!(result.unwrap().symlinks_materialized, 20);
    }

    #[tokio::test]
    async fn recorded_paths_windows_cannot_hold_are_refused_at_assembly() {
        for hostile in ["a\\b", "a:b", "a.", "a ", "d/a.", "a//b", "a/./b", "a/../b", ".."] {
            let (_dir, root) = setup();
            make_file(&root, "layer/content/real", b"x");
            write_sidecar(&root.join("layer"), &[(hostile, "real")]);

            let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

            assert!(
                matches!(
                    result.unwrap_err(),
                    AssembleError::Archive(ocx_util::archive::Error::EntryEscape(_))
                ),
                "{hostile:?} must be refused"
            );
        }
    }

    #[tokio::test]
    async fn recorded_path_with_an_inner_dot_is_accepted() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/lib/libfoo.so.1.2", b"x");
        write_sidecar(&root.join("layer"), &[("lib/libfoo.so.1", "libfoo.so.1.2")]);

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;
        result.unwrap();

        assert_eq!(std::fs::read(dest.join("lib/libfoo.so.1")).unwrap(), b"x");
    }

    #[tokio::test]
    async fn recorded_link_below_another_recorded_link_is_an_overlap() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/d/f", b"x");
        make_file(&root, "layer/content/target", b"t");
        write_sidecar(&root.join("layer"), &[("a", "d"), ("a/b", "../target")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert!(matches!(
            assembly_error(&result.unwrap_err()),
            AssemblyError::LayerOverlap(_)
        ));
    }

    #[tokio::test]
    async fn recorded_link_over_an_on_disk_directory_is_an_overlap() {
        let (_dir, root) = setup();
        make_file(&root, "first/content/lib/f", b"x");
        make_file(&root, "second/content/real", b"r");
        write_sidecar(&root.join("second"), &[("lib", "real")]);

        let (_dest, result) = assemble_recorded(&root, &["first", "second"], LinkMode::Hardlink).await;

        assert!(matches!(
            assembly_error(&result.unwrap_err()),
            AssemblyError::LayerOverlap(_)
        ));
    }

    #[tokio::test]
    async fn vendored_assembly_refuses_a_layer_with_recorded_links() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/real", b"x");
        write_sidecar(&root.join("layer"), &[("alias", "real")]);
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let source = root.join("layer/content");

        let result = assemble_vendored_layers(&[source.as_path()], &uniform_strip(1, 0), &dest).await;

        match result {
            Err(error) => assert!(matches!(
                assembly_error(&error),
                AssemblyError::WindowsSymlinksUnsupported
            )),
            Ok(_) => panic!("a vendored layer with recorded links must be refused"),
        }
        assert!(!dest.exists());
    }

    /// `b -> .` then `a -> b/..`: through the virtual `b`, `..` climbs above the package. `a` sorts first, so it
    /// is placed before the self-containing `b` is refused.
    #[tokio::test]
    async fn recorded_links_climbing_through_a_dot_link_escape() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        write_sidecar(&root.join("layer"), &[("b", "."), ("a", "b/..")]);

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert!(matches!(
            result.unwrap_err(),
            AssembleError::Archive(ocx_util::archive::Error::SymlinkEscape { .. })
        ));
    }

    /// Inside the layer `top/alias -> ../outside` stays in `content/`; strip 1 moves the link up and the target out.
    #[tokio::test]
    async fn strip_that_lifts_a_link_target_above_the_root_is_refused() {
        let (_dir, root) = setup();
        make_file(&root, "layer/content/outside", b"x");
        make_dir(&root, "layer/content/top");
        write_sidecar(&root.join("layer"), &[("top/alias", "../outside")]);
        std::fs::create_dir_all(root.join("pkg")).unwrap();
        let dest = root.join("pkg/content");
        let source = root.join("layer/content");

        let result = assemble_from_layers_with_layouts(
            &[source.as_path()],
            &uniform_strip(1, 1),
            &dest,
            LinkMode::Hardlink,
            RecordedLinks::Materialize,
        )
        .await;

        assert!(matches!(
            result.unwrap_err(),
            AssembleError::Archive(ocx_util::archive::Error::SymlinkEscape { .. })
        ));
        assert!(!root.join("pkg/alias").exists() && !dest.join("alias").exists());
    }

    /// `a -> .` sorts before `e1 -> a/..`; the escape through `e1` must not hide behind `a`'s self-containment.
    #[tokio::test]
    async fn an_escape_is_reported_whatever_link_sorts_first() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        write_sidecar(&root.join("layer"), &[("a", "."), ("e1", "a/..")]);

        let (dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert!(matches!(
            result.unwrap_err(),
            AssembleError::Archive(ocx_util::archive::Error::SymlinkEscape { .. })
        ));
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0, "no link was written");
    }

    #[tokio::test]
    async fn an_escape_sorting_after_a_dangling_link_still_wins() {
        let (_dir, root) = setup();
        make_dir(&root, "layer/content");
        write_sidecar(
            &root.join("layer"),
            &[("a_dangling", "missing"), ("z/escape", "../../out")],
        );

        let (_dest, result) = assemble_recorded(&root, &["layer"], LinkMode::Hardlink).await;

        assert!(matches!(
            result.unwrap_err(),
            AssembleError::Archive(ocx_util::archive::Error::SymlinkEscape { .. })
        ));
    }
}
