// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx vendor` and `ocx package vendor`: write a relocatable directory of packages, launchers and a manifest.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::{StreamExt, TryStreamExt};
use ocx_launch::launch::{
    DependencyRow, DirectRecord, EnvVarAttribution, LaunchKind, NameAttribution, PackageRow, RECORD_EXTENSION,
};
use ocx_oci::{Digest, OperatingSystem, PackageRef, PinnedIdentity, PinnedPackageRef, Platform};
use ocx_package::install_info::InstallInfo;
use ocx_package::metadata::env::apply::{ListSeparatorError, reconcile_list_separators};
use ocx_package::metadata::env::entry::Entry;
use ocx_package::metadata::template::scanner::{Segment, Token, TokenShape, scan};
use ocx_package::metadata::template::{TemplateResolver, Usage};
use ocx_package::report::{Body, InspectReport, PackageInspect};
use ocx_package::vendor::{
    HardlinkGroup, LinkModes, MANIFEST_FILE, SCHEMA_VERSION, SymlinkEntry, VendorLauncher, VendorManifest,
    VendorPackage, VendorTree,
};
use ocx_project::{SelectedTool, ToolSource, resolve_selected_tools};
use ocx_store::file_structure::{PackageKey, StagedTree, VendorLayout, normalise_written_file};
use ocx_util::fs::path::RelativePath;
use ocx_util::fs::{EmptyOrAbsentError, ensure_empty_or_absent};

use super::closure::{ClosureEdge, ClosureNode};
use super::common::load_object_data;
use super::inspect::{InspectOptions, InspectResult};
use super::pull::{SetupGroups, VendorTarget, setup_vendored};
use super::toolchain_names::{NotEnumerablePolicy, exposed_names, fold_case_insensitive, is_record_name};
use crate::PackageManager;
use crate::composer::{VendorComposition, VendorPatchSet};
use crate::concurrency::Concurrency;
use crate::error::{PackageError, PackageErrorKind};

/// What to vendor.
#[derive(Debug, Clone)]
pub enum VendorSelection {
    /// What `ocx exec` selects from the project lock: `select_tool_set`, the name filter and the duplicate
    /// check already applied by the caller, host leaves still unresolved.
    Project {
        selected: Vec<SelectedTool>,
        /// The selected groups after `all` expansion, as the manifest records them.
        groups: Vec<String>,
    },
    /// Named packages, resolved as every `ocx package` verb resolves them: each as typed, then expanded.
    Packages(Vec<(String, PackageRef)>),
}

/// What `ocx vendor` and `ocx package vendor` were asked to write.
#[derive(Debug, Clone)]
pub struct VendorRequest {
    /// The vendor directory: absent or empty, never a symlink.
    pub output: PathBuf,
    pub platform: Platform,
    pub selection: VendorSelection,
    /// The report's top-level `env`, as `ocx inspect` composes it: project `[env]`, group `env`, then `--env`.
    ///
    /// Reported only; no launcher applies these entries.
    pub env: Vec<Entry>,
    /// Write `manifest.json` only: no package content, no launcher.
    pub manifest_only: bool,
    /// How each kind of link is written; ignored under `manifest_only`.
    pub link_modes: LinkModes,
    /// Whether the site patches that match the selection are written into the directory.
    pub patches: VendorPatches,
}

/// Whether a vendor run bakes the matching site patches into its directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VendorPatches {
    /// The packages as published; the bytes a run without the switch writes.
    Off,
    /// Packages plus the companions the patch configuration matches to them.
    Baked {
        /// Repositories (`registry/repository`) a project opted out of patching, as `ocx exec` skips them.
        no_patches: BTreeSet<String>,
    },
}

/// Whether the run wrote package content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorContent {
    Present,
    Absent,
}

/// One package of a vendored set.
#[derive(Debug, Clone)]
pub struct VendoredPackage {
    pub identifier: PackageRef,
    pub pinned: PinnedPackageRef,
}

#[derive(Debug, Clone)]
pub struct VendorOutcome {
    pub output_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub content: VendorContent,
    pub platform: Platform,
    pub packages: Vec<VendoredPackage>,
    pub tool_count: usize,
    /// Bytes this run wrote.
    pub written_size: u64,
}

/// Why a vendor run refused or failed.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum VendorError {
    /// The output directory exists and is not an empty directory, or is a symlink.
    #[error("vendor output '{}' exists and is not an empty directory; name a new or empty directory", .path.display())]
    #[exit(
        UsageError,
        slug = "vendor_output_not_empty",
        summary = "The vendor output directory exists and is not an empty directory"
    )]
    OutputNotEmpty { path: PathBuf },
    /// A symbolic link dangles, escapes its package, loops, forms a cycle or exceeds the copy limit, or a name or path breaks the manifest's path rules.
    #[error("path cannot be vendored: {path}")]
    #[exit(
        DataError,
        slug = "vendor_path_unrepresentable",
        summary = "A symbolic link dangles, escapes its package, loops, forms a cycle or exceeds the copy limit, or a name or path breaks the manifest's path rules"
    )]
    PathUnrepresentable { path: String },
    /// Two separators for one `list` key, or a value its separator edges: `ocx exec` refuses the same rows.
    #[error(transparent)]
    #[exit(delegate = 0)]
    ListSeparator(#[from] ListSeparatorError),
    /// Resolution, pull, store or I/O failure; classified as its own error.
    #[error(transparent)]
    #[exit(delegate = 0)]
    Package(#[from] crate::Error),
}

impl PackageManager {
    /// Writes the vendor directory `request` describes.
    ///
    /// # Errors
    ///
    /// [`VendorError::OutputNotEmpty`] before any network request, [`VendorError::PathUnrepresentable`] for a link,
    /// name or path the directory cannot hold; resolution, pull and I/O failures as [`VendorError::Package`].
    pub async fn vendor(&self, request: VendorRequest) -> Result<VendorOutcome, VendorError> {
        ensure_output_is_free(&request.output).await?;
        let mut selection = select(self, &request).await?;
        let reports = std::mem::take(&mut selection.reports);
        let mut manifest = build_manifest(&request, &selection, reports, &|platform| {
            ocx_store::shim::blob_for(platform).is_some()
        })?;
        let staged = stage(&request.output).await?;
        let content = match manifest.vendor.as_mut() {
            None => VendorContent::Absent,
            Some(tree) => {
                write_content(self, &request, &selection, tree, staged.path()).await?;
                VendorContent::Present
            }
        };
        let written_size = publish(&request.output, staged, &manifest).await?;
        Ok(VendorOutcome {
            manifest_path: VendorLayout::new(&request.output).manifest_file(),
            output_dir: request.output,
            content,
            platform: request.platform,
            packages: manifest_packages(&selection),
            tool_count: manifest.vendor.as_ref().map_or(0, |tree| tree.launchers.len()),
            written_size,
        })
    }
}

/// `DIR` is absent or an empty directory, and never a symlink, before any request is made.
async fn ensure_output_is_free(output: &Path) -> Result<(), VendorError> {
    let refused = || VendorError::OutputNotEmpty {
        path: output.to_path_buf(),
    };
    if tokio::fs::symlink_metadata(output)
        .await
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(refused());
    }
    match ensure_empty_or_absent(output).await {
        Ok(()) => Ok(()),
        Err(EmptyOrAbsentError::Io { path, source }) => {
            Err(VendorError::Package(crate::Error::InternalFile(path, source)))
        }
        Err(_) => Err(refused()),
    }
}

/// The selected packages, each with its metadata-only dependency closure, and the platforms they all offer.
struct Selection {
    closures: ClosureSet,
    /// The vendored name of every package of the run, built once so every path writer agrees.
    keys: BTreeMap<Digest, PackageKey>,
    /// The companions the patch configuration matched; `None` unless the run bakes patches and writes content.
    patches: Option<VendorPatchSet>,
    /// Per package with an entry-point directory, its companions on the private surface; empty without `patches`.
    entry_patches: Vec<EntryPatches>,
    /// One inspect entry per root, as `ocx inspect --resolve --closure` builds it.
    reports: Vec<PackageInspect>,
}

// `PackageInspect` is a wire type with no `Debug`.
impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Selection")
            .field("closures", &self.closures)
            .field("keys", &self.keys)
            .field("patches", &self.patches)
            .field("entry_patches", &self.entry_patches)
            .finish_non_exhaustive()
    }
}

impl Selection {
    /// Every patch set of the run: the launchers' first, then each entry point's.
    fn patch_sets(&self) -> impl Iterator<Item = &VendorPatchSet> {
        self.patches
            .iter()
            .chain(self.entry_patches.iter().map(|entry| &entry.set))
    }
}

/// What `ocx launcher exec` composes for the entry points of one package: the package as its own root, and the
/// companions its private surface matches.
#[derive(Debug)]
struct EntryPatches {
    /// The package without its advisory tag.
    key: PinnedPackageRef,
    root: Arc<InstallInfo>,
    set: VendorPatchSet,
}

/// The nodes of several closures laid end to end, as `toolchain_surface` merges them, and where each root's own run sits.
///
/// One slice, so the name algebra walks every root's nodes in the one order it walks a rendered toolchain's.
#[derive(Debug)]
struct ClosureSet {
    roots: Vec<SelectedRoot>,
    surface: Vec<ClosureNode>,
}

impl ClosureSet {
    /// `root`'s closure: its dependencies first and the root last.
    fn nodes(&self, root: &SelectedRoot) -> &[ClosureNode] {
        &self.surface[root.nodes.clone()]
    }
}

/// One package the run vendors, resolved for the requested platform.
#[derive(Debug)]
struct SelectedRoot {
    /// As the selection named it: a lock leaf, or the identifier on the command line.
    requested: PackageRef,
    pinned: PinnedPackageRef,
    /// Where this root's closure sits in [`ClosureSet::surface`].
    nodes: Range<usize>,
}

/// A package the selection names, before its leaf and closure are read.
struct PickedRoot {
    /// The report's `name`: the binding, or the package as typed.
    name: String,
    /// The report's `identifier`: the `ocx.toml` declaration, or the expanded package.
    declared: PackageRef,
    requested: PackageRef,
}

/// Selects the packages `request` names, reads their closures and checks their trust, all from manifests.
///
/// No layer is fetched here, so the manifest-only run and the full run share every refusal that precedes content.
async fn select(manager: &PackageManager, request: &VendorRequest) -> Result<Selection, VendorError> {
    let picked = match &request.selection {
        // The `no_host_platform_manifest` (78) refusal `ocx exec` raises, before the network.
        // `resolve_selected_tools` keeps the selection's order, so each tool zips back to its declaration.
        VendorSelection::Project { selected, .. } => resolve_selected_tools(selected, &request.platform)
            .map_err(|error| VendorError::Package(error.into()))?
            .into_iter()
            .zip(selected)
            .map(|(tool, chosen)| PickedRoot {
                name: tool.binding,
                declared: match &chosen.source {
                    ToolSource::Locked(bound) => bound.declared().clone(),
                    ToolSource::Explicit(identifier) => identifier.clone(),
                },
                requested: tool.identifier,
            })
            .collect(),
        VendorSelection::Packages(packages) => packages
            .iter()
            .map(|(typed, package)| PickedRoot {
                name: typed.clone(),
                declared: package.clone(),
                requested: package.clone(),
            })
            .collect(),
    };
    let (closures, reports) = read_closures(manager, picked, &request.platform).await?;
    let verified = verify_selection(manager, &closures).await?;
    let (patches, entry_patches) = match &request.patches {
        // `--manifest-only` writes no content, so it has no companion to place and fetches none.
        VendorPatches::Baked { no_patches } if !request.manifest_only => {
            let (patches, entry_patches) = resolve_patches(manager, &closures, no_patches, &request.platform).await?;
            let sets = std::iter::once(&patches).chain(entry_patches.iter().map(|entry| &entry.set));
            verify_patches(manager, verified, sets).await?;
            (Some(patches), entry_patches)
        }
        _ => (None, Vec::new()),
    };
    let sets = patches.iter().chain(entry_patches.iter().map(|entry| &entry.set));
    let keys = package_keys_of(&closures.surface, sets)?;
    Ok(Selection {
        closures,
        keys,
        patches,
        entry_patches,
        reports,
    })
}

/// The companions the patch configuration matches to the selection, installed, before any key exists: the set of
/// the launchers in `l/`, and one per package whose entry points get a launcher.
///
/// Every rule or companion that cannot be applied fails the run: a vendored tree never evaluates a rule when it runs.
async fn resolve_patches(
    manager: &PackageManager,
    closures: &ClosureSet,
    no_patches: &BTreeSet<String>,
    platform: &Platform,
) -> Result<(VendorPatchSet, Vec<EntryPatches>), VendorError> {
    // A vendor run pulls no package, so nothing else has read the descriptors of its roots into the store.
    let requested: Vec<PackageRef> = closures.roots.iter().map(|root| root.requested.clone()).collect();
    manager
        .discover_vendor_patches(&requested, no_patches, platform, Concurrency::cores())
        .await
        .map_err(VendorError::Package)?;
    let roots = compose_roots_of(manager, closures).await?;
    // Names the packages the patch set must be matched against; the final keys also cover the companions.
    let base_keys = package_keys_of(&closures.surface, std::iter::empty())?;
    // Boxed: the patch-set future is large, and unboxed it overflows the compiler's layout depth in callers' tests.
    let launchers = Box::pin(manager.resolve_vendor_patches(&roots, base_keys, no_patches, platform))
        .await
        .map_err(VendorError::Package)?;
    let entries = resolve_entrypoint_patches(manager, closures, &roots, &launchers, no_patches, platform).await?;
    Ok((launchers, entries))
}

/// The patch set of each package that gets entry-point launchers: those of the closure, and those a companion's
/// dependencies put on `PATH`. A set can name more such packages, so the walk runs until none is new.
async fn resolve_entrypoint_patches(
    manager: &PackageManager,
    closures: &ClosureSet,
    roots: &[Arc<InstallInfo>],
    launchers: &VendorPatchSet,
    no_patches: &BTreeSet<String>,
    platform: &Platform,
) -> Result<Vec<EntryPatches>, VendorError> {
    // Without a launcher blob no `e/` directory is written.
    if ocx_store::shim::blob_for(platform).is_none() {
        return Ok(Vec::new());
    }
    let mut pending: Vec<(PinnedPackageRef, Option<&ClosureNode>)> = closures
        .surface
        .iter()
        .filter(|node| !node.entrypoints.is_empty())
        .map(|node| (node.identifier.strip_advisory(), Some(node)))
        .collect();
    let keys = package_keys_of(&closures.surface, [launchers])?;
    let composition = manager
        .compose_vendor(roots, keys, Some(launchers))
        .await
        .map_err(VendorError::Package)?;
    queue_entrypoint_packages(&mut pending, &composition);
    let mut done: Vec<EntryPatches> = Vec::new();
    while let Some((key, node)) = pending.get(done.len()).cloned() {
        let root = match node {
            Some(node) => entrypoint_root(manager, roots, node, platform).await?,
            None => installed_root(manager, &key).await?,
        };
        let known = std::iter::once(launchers).chain(done.iter().map(|entry| &entry.set));
        let set = Box::pin(manager.resolve_vendor_entrypoint_patches(
            &root,
            package_keys_of(&closures.surface, known)?,
            no_patches,
            platform,
        ))
        .await
        .map_err(VendorError::Package)?;
        let known = std::iter::once(launchers)
            .chain(done.iter().map(|entry| &entry.set))
            .chain([&set]);
        let composition = manager
            .compose_vendor_entrypoint(&root, package_keys_of(&closures.surface, known)?, Some(&set))
            .await
            .map_err(VendorError::Package)?;
        queue_entrypoint_packages(&mut pending, &composition);
        done.push(EntryPatches { key, root, set });
    }
    Ok(done)
}

/// Adds the packages whose entry-point directory `composition` puts on `PATH` to `pending`, once each.
fn queue_entrypoint_packages(
    pending: &mut Vec<(PinnedPackageRef, Option<&ClosureNode>)>,
    composition: &VendorComposition,
) {
    for identifier in &composition.entrypoint_packages {
        let key = identifier.strip_advisory();
        if !pending.iter().any(|(known, _)| *known == key) {
            pending.push((key, None));
        }
    }
}

/// `identifier` as the root `ocx launcher exec` composes for it: a package a companion's install left in the store.
async fn installed_root(
    manager: &PackageManager,
    identifier: &PinnedPackageRef,
) -> Result<Arc<InstallInfo>, VendorError> {
    let store = &manager.file_structure().packages;
    let (metadata, resolved) = load_object_data(store, &store.content(identifier))
        .await
        .map_err(VendorError::Package)?;
    Ok(Arc::new(InstallInfo::new(
        identifier.clone(),
        metadata,
        resolved,
        ocx_store::file_structure::PackageDir {
            dir: store.path(identifier),
        },
    )))
}

/// Resolves every pick for `platform` and reads its closure from config blobs alone, with each pick's inspect entry.
async fn read_closures(
    manager: &PackageManager,
    picked: Vec<PickedRoot>,
    platform: &Platform,
) -> Result<(ClosureSet, Vec<PackageInspect>), VendorError> {
    let requested: Vec<PackageRef> = picked.iter().map(|root| root.requested.clone()).collect();
    let options = InspectOptions {
        resolve: true,
        closure: true,
    };
    let inspected = manager
        .inspect_all(requested, platform.clone(), options)
        .await
        .map_err(VendorError::Package)?;
    let mut roots = Vec::with_capacity(picked.len());
    let mut reports = Vec::with_capacity(picked.len());
    let mut surface = Vec::new();
    for (root, mut result) in picked.into_iter().zip(inspected) {
        let InspectResult::Resolved { pinned, closure, .. } = &mut result else {
            return Err(no_resolved_closure(&root.requested));
        };
        let Some(closure) = closure.take() else {
            return Err(no_resolved_closure(&root.requested));
        };
        let pinned = pinned.clone();
        // The closure is projected by reference and put back, so the walk below keeps its nodes.
        let mut report = crate::report::package_inspect(root.name, root.declared, platform.clone(), result)
            .map_err(|error| VendorError::Package(error.into()))?;
        if let Body::Resolved { closure: slot, .. } = &mut report.body {
            *slot = Some(crate::report::closure_out(&closure));
        }
        reports.push(report);
        let start = surface.len();
        surface.extend(closure.nodes);
        roots.push(SelectedRoot {
            requested: root.requested,
            pinned,
            nodes: start..surface.len(),
        });
    }
    Ok((ClosureSet { roots, surface }, reports))
}

fn no_resolved_closure(requested: &PackageRef) -> VendorError {
    failed(
        requested,
        PackageErrorKind::Internal(crate::error::file_error(
            requested.to_string(),
            std::io::Error::other("inspect returned no resolved closure"),
        )),
    )
}

/// The trust checks an install runs before it fetches a layer, once per package of the closure.
///
/// Sequential: a closure is a handful of packages and the first refusal must be the same one on every run.
async fn verify_selection(manager: &PackageManager, closures: &ClosureSet) -> Result<Verified, VendorError> {
    let mut verified = Verified::default();
    for root in &closures.roots {
        for node in closures.nodes(root) {
            // The request that named a root decides which declaration its publisher round reads; a dependency is pinned.
            let requested = if node.is_root {
                &root.requested
            } else {
                node.identifier.as_identifier()
            };
            verified.check(manager, &node.identifier, requested).await?;
        }
    }
    Ok(verified)
}

/// The same checks for what a patch set adds: each companion under the request its rule names, and each package of
/// its closure as pinned.
///
/// A fetched companion passed them inside its pull; one found in the store did not, and a tree that is distributed
/// must not hold a package its policy would refuse.
async fn verify_patches<'a>(
    manager: &PackageManager,
    mut verified: Verified,
    sets: impl IntoIterator<Item = &'a VendorPatchSet>,
) -> Result<(), VendorError> {
    for companion in sets.into_iter().flat_map(VendorPatchSet::companions) {
        for identifier in &companion.closure {
            verified.check(manager, identifier, identifier.as_identifier()).await?;
        }
        verified
            .check(manager, companion.install.identifier(), &companion.identifier)
            .await?;
    }
    Ok(())
}

/// The packages a run has verified, so none is checked twice.
#[derive(Default)]
struct Verified {
    /// A pinned sighting runs a weaker round than a tagged one, so it never stands in for a tagged sighting.
    seen: Vec<(PinnedPackageRef, bool)>,
}

impl Verified {
    async fn check(
        &mut self,
        manager: &PackageManager,
        identifier: &PinnedPackageRef,
        requested: &PackageRef,
    ) -> Result<(), VendorError> {
        let leaf = (identifier.strip_advisory(), requested.digest().is_some());
        if self.seen.contains(&leaf) {
            return Ok(());
        }
        // `--index DIR` is a read-only input: a vendor run never grows it.
        manager
            .read_only_view()
            .maybe_auto_verify_requested(identifier.as_identifier(), requested)
            .await
            .map_err(|kind| failed(identifier.as_identifier(), kind))?;
        self.seen.push(leaf);
        Ok(())
    }
}

/// A selection-half failure of `identifier`, classified by its own kind.
fn failed(identifier: &PackageRef, kind: PackageErrorKind) -> VendorError {
    VendorError::Package(crate::Error::ResolveFailed(vec![PackageError::new(
        identifier.clone(),
        kind,
    )]))
}

// ── Document half: the manifest from the selection alone ─────────────────────

fn folds_case(platform: &Platform) -> bool {
    matches!(
        platform,
        Platform::Specific {
            os: OperatingSystem::Windows | OperatingSystem::Darwin,
            ..
        }
    )
}

fn is_windows(platform: &Platform) -> bool {
    matches!(
        platform,
        Platform::Specific {
            os: OperatingSystem::Windows,
            ..
        }
    )
}

/// Builds `manifest.json` from the selection: the inspect report of `reports`, and under a full run the `vendor`
/// object with its launcher list; the full run adds the package rows.
///
/// `has_launcher` answers whether a launcher blob exists for the platform; without one no launcher is written, so
/// the list is empty. The launcher names are checked in both modes, so `--manifest-only` refuses what a full run does.
///
/// # Errors
///
/// [`VendorError::PathUnrepresentable`] for a name or path breaking the manifest's path rules; a closure node the
/// name algebra cannot read as [`VendorError::Package`].
fn build_manifest(
    request: &VendorRequest,
    selection: &Selection,
    reports: Vec<PackageInspect>,
    has_launcher: &dyn Fn(&Platform) -> bool,
) -> Result<VendorManifest, VendorError> {
    let launchers = launchers_of(selection, &request.platform, has_launcher)?;
    Ok(VendorManifest {
        schema_version: SCHEMA_VERSION,
        report: InspectReport::new(
            Some(&request.platform),
            reports,
            crate::report::env_entries(&request.env),
        ),
        vendor: (!request.manifest_only).then(|| VendorTree {
            link_mode: request.link_modes,
            packages: Vec::new(),
            launchers,
        }),
    })
}

/// One `l/NAME` launcher per name on the interface surface, after the case fold on a folding target.
fn launchers_of(
    selection: &Selection,
    platform: &Platform,
    has_launcher: &dyn Fn(&Platform) -> bool,
) -> Result<Vec<VendorLauncher>, VendorError> {
    let windows = is_windows(platform);
    let mut exposed =
        exposed_names(&selection.closures.surface, NotEnumerablePolicy::Skip).map_err(crate::Error::from)?;
    // Windows and macOS default to case-folding filesystems: two names differing by case would share one launcher file.
    if folds_case(platform) {
        exposed = fold_case_insensitive(exposed);
    }
    let mut launchers = Vec::with_capacity(exposed.len());
    for name in exposed.keys() {
        let name = name.as_str();
        refuse_record_name(name)?;
        launchers.push(VendorLauncher {
            name: name.to_owned(),
            launcher_path: checked_path(VendorLayout::relative_launcher(name, windows), windows)?,
            record_path: checked_path(VendorLayout::relative_record(name), windows)?,
        });
    }
    if !has_launcher(platform) {
        // No blob for the platform: nothing is written, so nothing is listed; the names stay in the report.
        launchers.clear();
    }
    Ok(launchers)
}

/// A name ending in `.launch` would be some launcher's record file; the same on every target.
fn refuse_record_name(name: &str) -> Result<(), VendorError> {
    if is_record_name(name) {
        return Err(VendorError::PathUnrepresentable {
            path: format!("{name} (a name ending in .{RECORD_EXTENSION} collides with a launcher record)"),
        });
    }
    Ok(())
}

/// `path` when it obeys the manifest's path rules for the target.
fn checked_path(path: String, windows: bool) -> Result<RelativePath, VendorError> {
    if let Err(violation) = VendorLayout::check_relative_path(&path, windows) {
        return Err(VendorError::PathUnrepresentable {
            path: format!("{path} ({violation:?})"),
        });
    }
    relative(&path)
}

/// `path` as the manifest's typed relative path.
fn relative(path: &str) -> Result<RelativePath, VendorError> {
    RelativePath::parse(path).map_err(|violation| VendorError::PathUnrepresentable {
        path: format!("{path} ({violation})"),
    })
}

/// Each root of `closures` as a compose root over its own closure; no package directory is read.
async fn compose_roots_of(
    manager: &PackageManager,
    closures: &ClosureSet,
) -> Result<Vec<Arc<InstallInfo>>, VendorError> {
    let mut composed = Vec::with_capacity(closures.roots.len());
    for root in &closures.roots {
        composed.push(closure_root_of(manager, closures.nodes(root), &root.pinned, &root.requested).await?);
    }
    Ok(composed)
}

async fn closure_root_of(
    manager: &PackageManager,
    nodes: &[ClosureNode],
    pinned: &PinnedPackageRef,
    requested: &PackageRef,
) -> Result<Arc<InstallInfo>, VendorError> {
    // Only named, never read or written: `closure_root` wants a slot, and a vendor composition names no host path.
    // `fs.shims` is the tree an older ocx owns.
    let shim = manager.file_structure().shims.shim_dir(pinned);
    manager
        .closure_root(nodes, shim)
        .await
        .map_err(|kind| failed(requested, kind))
}

/// The compose root of `node` as its own root, for its entry points' private environment.
async fn entrypoint_root(
    manager: &PackageManager,
    roots: &[Arc<InstallInfo>],
    node: &ClosureNode,
    platform: &Platform,
) -> Result<Arc<InstallInfo>, VendorError> {
    let key = node.identifier.strip_advisory();
    if let Some(root) = roots.iter().find(|root| root.identifier().strip_advisory() == key) {
        return Ok(Arc::clone(root));
    }
    // A dependency's closure is relative to itself, so it is read again rather than cut out of its dependent's.
    let requested: PackageRef = node.identifier.clone().into();
    let (set, _) = read_closures(
        manager,
        vec![PickedRoot {
            name: requested.to_string(),
            declared: requested.clone(),
            requested: requested.clone(),
        }],
        platform,
    )
    .await?;
    let root = &set.roots[0];
    closure_root_of(manager, set.nodes(root), &root.pinned, &requested).await
}

/// The vendored name of every package in `surface` and in the companions every set of `patches` adds.
///
/// # Errors
///
/// [`VendorError::PathUnrepresentable`] when two packages of the run share a name.
fn package_keys_of<'a>(
    surface: &[ClosureNode],
    patches: impl IntoIterator<Item = &'a VendorPatchSet>,
) -> Result<BTreeMap<Digest, PackageKey>, VendorError> {
    // One deduplicated set: a companion the base holds, or two packages share, is one package.
    let digests: BTreeSet<Digest> = surface
        .iter()
        .map(|node| node.identifier.digest())
        .chain(patches.into_iter().flat_map(VendorPatchSet::digests))
        .collect();
    VendorLayout::package_keys(&digests).map_err(|clash| VendorError::PathUnrepresentable {
        path: format!(
            "packages {} and {} share one vendored directory name",
            clash.first, clash.second
        ),
    })
}

/// `digest`'s vendored name; every package of the surface has one.
fn key_of<'a>(keys: &'a BTreeMap<Digest, PackageKey>, digest: &Digest) -> Result<&'a PackageKey, VendorError> {
    keys.get(digest).ok_or_else(|| VendorError::PathUnrepresentable {
        path: format!("package {digest} has no vendored directory name"),
    })
}

/// The packages of the manifest as the report lists them.
fn manifest_packages(selection: &Selection) -> Vec<VendoredPackage> {
    let mut packages: BTreeMap<String, VendoredPackage> = BTreeMap::new();
    for node in &selection.closures.surface {
        packages
            .entry(node.identifier.digest().to_string())
            .or_insert_with(|| VendoredPackage {
                identifier: node.identifier.as_identifier().without_digest(),
                pinned: node.identifier.clone(),
            });
    }
    packages.into_values().collect()
}

/// A fresh staging directory beside `output`, removed on drop unless published.
async fn stage(output: &Path) -> Result<StagedTree, VendorError> {
    let target = output.to_path_buf();
    tokio::task::spawn_blocking(move || StagedTree::create(&target))
        .await
        .map_err(|error| joined(output, error))?
        .map_err(|error| VendorError::Package(crate::Error::from(error)))
}

fn joined(output: &Path, error: tokio::task::JoinError) -> VendorError {
    VendorError::Package(crate::error::join_error(output, error))
}

/// Writes `manifest.json` last into `staged`, renames it onto `output` and returns the bytes the tree holds.
async fn publish(output: &Path, staged: StagedTree, manifest: &VendorManifest) -> Result<u64, VendorError> {
    let mut bytes = serde_json::to_vec_pretty(manifest).map_err(crate::Error::from)?;
    bytes.push(b'\n');
    let manifest_path = staged.path().join(MANIFEST_FILE);
    tokio::fs::write(&manifest_path, &bytes)
        .await
        .map_err(|error| crate::error::file_error(&manifest_path, error))?;
    // The host umask and clock must not reach the vendored bytes.
    let normalised = manifest_path.clone();
    tokio::task::spawn_blocking(move || normalise_written_file(&normalised, 0o644))
        .await
        .map_err(|error| joined(output, error))?
        .map_err(|error| crate::error::file_error(&error.path, error.cause))?;
    let written_size = tree_size(staged.path()).await?;
    tokio::task::spawn_blocking(move || staged.publish())
        .await
        .map_err(|error| joined(output, error))?
        .map_err(|error| match error.cause.kind() {
            // `DIR` changed between the early check and the rename: the same refusal, not an I/O fault.
            std::io::ErrorKind::DirectoryNotEmpty
            | std::io::ErrorKind::NotADirectory
            | std::io::ErrorKind::AlreadyExists => VendorError::OutputNotEmpty {
                path: output.to_path_buf(),
            },
            _ => VendorError::Package(crate::Error::from(error)),
        })?;
    Ok(written_size)
}

/// The summed size of the regular files under `root`; a link counts for nothing.
async fn tree_size(root: &Path) -> Result<u64, VendorError> {
    let io = |path: &Path, error| VendorError::Package(crate::Error::InternalFile(path.to_path_buf(), error));
    let mut total = 0;
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let mut entries = tokio::fs::read_dir(&directory)
            .await
            .map_err(|error| io(&directory, error))?;
        while let Some(entry) = entries.next_entry().await.map_err(|error| io(&directory, error))? {
            let file_type = entry.file_type().await.map_err(|error| io(&entry.path(), error))?;
            if file_type.is_dir() {
                pending.push(entry.path());
            } else if file_type.is_file() {
                total += entry.metadata().await.map_err(|error| io(&entry.path(), error))?.len();
            }
        }
    }
    Ok(total)
}

// ── Content half: packages, launchers and sidecars ───────────────────────────

/// Packages pulled at once; a closure is a handful of packages, and each pull bounds its own layers.
const PULL_CONCURRENCY: usize = 8;

/// Copies every package of the closure into `staging` under the request's link modes, lists each in `tree.packages`,
/// then writes the launchers and records `tree` names.
async fn write_content(
    manager: &PackageManager,
    request: &VendorRequest,
    selection: &Selection,
    tree: &mut VendorTree,
    staging: &Path,
) -> Result<(), VendorError> {
    let platform = &request.platform;
    let layout = VendorLayout::new(staging);
    let groups = SetupGroups::new();
    let has_blob = ocx_store::shim::blob_for(platform).is_some();

    // Every package once, keyed by digest, which is also the order the manifest lists them in. A package the base
    // closure holds keeps its place there; one only a companion brings has entry points when `ocx exec` puts them
    // on `PATH`.
    let mut placements: BTreeMap<String, (&PinnedPackageRef, bool)> = BTreeMap::new();
    for node in &selection.closures.surface {
        placements
            .entry(node.identifier.digest().to_string())
            .or_insert((&node.identifier, !node.entrypoints.is_empty()));
    }
    for identifier in selection.patch_sets().flat_map(patch_packages) {
        let has_entrypoints = selection
            .entry_patches
            .iter()
            .any(|entry| entry.key == identifier.strip_advisory());
        placements
            .entry(identifier.digest().to_string())
            .or_insert((identifier, has_entrypoints));
    }
    tree.packages = futures::stream::iter(placements.into_values())
        .map(|(identifier, has_entrypoints)| {
            let key = key_of(&selection.keys, &identifier.digest())?;
            Ok::<_, VendorError>(place_package(
                manager,
                platform,
                &layout,
                groups.clone(),
                identifier,
                has_entrypoints,
                key,
                request.link_modes,
                has_blob,
            ))
        })
        .try_buffered(PULL_CONCURRENCY)
        .try_collect()
        .await?;
    record_applied_patches(&mut tree.packages, selection.patch_sets())?;

    let writes_launchers =
        !tree.launchers.is_empty() || tree.packages.iter().any(|package| package.entrypoints_dir.is_some());
    if writes_launchers {
        write_launchers(manager, request, selection, tree, &layout).await?;
    }
    Ok(())
}

/// Lists on each package a companion was matched to, in match order, the companion as the package it is; a companion
/// matched on more than one surface is listed once.
fn record_applied_patches<'a>(
    packages: &mut [VendorPackage],
    sets: impl IntoIterator<Item = &'a VendorPatchSet>,
) -> Result<(), VendorError> {
    for patches in sets {
        for (matched, indices) in &patches.bases {
            let Some(row) = packages
                .iter_mut()
                .find(|row| *row.identity.digest() == matched.digest())
            else {
                // The run placed every package a patch set names; a missing row is a fault of the run itself.
                return Err(VendorError::Package(crate::Error::InternalPathInvalid(PathBuf::from(
                    matched.to_string(),
                ))));
            };
            for &index in indices {
                let companion = PinnedIdentity::from_pinned(patches.companions[index].install.identifier());
                if !row.patches.contains(&companion) {
                    row.patches.push(companion);
                }
            }
        }
    }
    Ok(())
}

/// Every package the companions of `patches` bring, each companion's closure before the companion, repeats included.
fn patch_packages(patches: &VendorPatchSet) -> impl Iterator<Item = &PinnedPackageRef> {
    patches.companions().iter().flat_map(|companion| {
        companion
            .closure
            .iter()
            .chain(std::iter::once(companion.install.identifier()))
    })
}

/// Pulls one package into the staging tree and lists what landed.
#[expect(
    clippy::too_many_arguments,
    reason = "one call site; each argument is a distinct input of the copy"
)]
async fn place_package(
    manager: &PackageManager,
    platform: &Platform,
    layout: &VendorLayout,
    groups: SetupGroups,
    identifier: &PinnedPackageRef,
    has_entrypoints: bool,
    key: &PackageKey,
    link_modes: LinkModes,
    has_blob: bool,
) -> Result<VendorPackage, VendorError> {
    // `--index DIR` is a read-only input: a vendor run never grows it.
    let manager = &manager.read_only_view().with_reported_chain_sizes();
    let requested: PackageRef = identifier.clone().into();
    let resolved = manager.resolve(&requested, platform.clone()).await.map_err(|kind| {
        VendorError::Package(crate::Error::InstallFailed(vec![PackageError::new(
            requested.clone(),
            kind,
        )]))
    })?;
    let pinned = resolved.pinned.clone();
    let target = VendorTarget::new(layout, key, link_modes);
    let (_, links) = setup_vendored(manager, &pinned, resolved, platform.clone(), groups, &target, None).await?;
    let mut symlinks: Vec<SymlinkEntry> = links
        .symlinks
        .into_iter()
        .map(|link| SymlinkEntry {
            path: link.path,
            target: link.target,
        })
        .collect();
    symlinks.sort_by(|a, b| a.path.cmp(&b.path));
    let mut hardlinks: Vec<HardlinkGroup> = links
        .hardlinks
        .into_iter()
        .map(|group| HardlinkGroup { paths: group.paths })
        .collect();
    hardlinks.sort_by(|a, b| a.paths.cmp(&b.paths));
    Ok(VendorPackage {
        identity: PinnedIdentity::from_pinned(identifier),
        package_dir: relative(&VendorLayout::relative_package_dir(key))?,
        content_dir: relative(&VendorLayout::relative_content_dir(key))?,
        // Entry-point launchers need a blob; without one `e/` is never written.
        entrypoints_dir: (has_blob && has_entrypoints)
            .then(|| relative(&VendorLayout::relative_entrypoint_dir(key)))
            .transpose()?,
        symlinks,
        hardlinks,
        patches: Vec::new(),
    })
}

/// Writes the launchers and records `tree` names: `l/NAME` per launcher row, `<entrypoints_dir>/NAME` per entry point.
async fn write_launchers(
    manager: &PackageManager,
    request: &VendorRequest,
    selection: &Selection,
    tree: &VendorTree,
    layout: &VendorLayout,
) -> Result<(), VendorError> {
    // Only a platform with a blob lists launchers or entry-point directories.
    let Some(blob) = ocx_store::shim::blob_for(&request.platform) else {
        return Ok(());
    };
    let writer = RecordWriter {
        manager,
        selection,
        tree,
        layout,
        platform: &request.platform,
        platform_object: platform_object(&request.platform)?,
        roots: compose_roots_of(manager, &selection.closures).await?,
        patch_packages: patch_package_rows(manager, selection).await?,
        blob,
        windows: is_windows(&request.platform),
    };

    let composition = manager
        .compose_vendor(&writer.roots, selection.keys.clone(), selection.patches.as_ref())
        .await
        .map_err(VendorError::Package)?;
    let base = writer.base(composition, selection.patches.as_ref())?;
    let names: Vec<&str> = tree.launchers.iter().map(|launcher| launcher.name.as_str()).collect();
    let bin = layout.resolve(VendorLayout::relative_launcher_dir());
    super::render_toolchain::render_direct_bin(&bin, &names, blob, writer.windows, &|name| {
        Ok(base.record(
            VendorLayout::relative_launcher(name, false),
            name.to_owned(),
            Vec::new(),
        ))
    })
    .await?;

    for package in &tree.packages {
        if let Some(dir) = &package.entrypoints_dir {
            writer.write_entrypoints(package, &dir.to_wire()).await?;
        }
    }
    Ok(())
}

/// The run's platform as the OCI object the record names.
fn platform_object(platform: &Platform) -> Result<serde_json::Map<String, serde_json::Value>, VendorError> {
    let value = serde_json::to_value(platform).map_err(crate::Error::from)?;
    Ok(serde_json::from_value(value).map_err(crate::Error::from)?)
}

/// What every record of one run is built from.
struct RecordWriter<'a> {
    manager: &'a PackageManager,
    selection: &'a Selection,
    tree: &'a VendorTree,
    layout: &'a VendorLayout,
    platform: &'a Platform,
    platform_object: serde_json::Map<String, serde_json::Value>,
    roots: Vec<Arc<InstallInfo>>,
    /// The packages only a companion brings, with the edges of each; empty without a patch set.
    patch_packages: Vec<PatchPackage>,
    blob: &'a [u8],
    windows: bool,
}

/// A package a site patch adds to a launcher record: placed and listed, never a launcher.
struct PatchPackage {
    /// `identifier` without its advisory tag.
    key: PinnedPackageRef,
    identifier: PinnedPackageRef,
    dependencies: Vec<ClosureEdge>,
    /// The names its entry points declare.
    entrypoints: Vec<String>,
}

/// Each package the run's patch sets bring once, in the order [`patch_packages`] yields them, with its declared edges.
///
/// Read from the package directory the companion's install left in the store, as the composer reads a dependency.
async fn patch_package_rows(manager: &PackageManager, selection: &Selection) -> Result<Vec<PatchPackage>, VendorError> {
    let store = &manager.file_structure().packages;
    let mut rows: Vec<PatchPackage> = Vec::new();
    for identifier in selection.patch_sets().flat_map(patch_packages) {
        let key = identifier.strip_advisory();
        if rows.iter().any(|known| known.key == key) {
            continue;
        }
        let (metadata, resolved) = load_object_data(store, &store.content(identifier))
            .await
            .map_err(VendorError::Package)?;
        let installed = resolved.by_repository();
        let dependencies = metadata
            .dependencies()
            .iter()
            .map(|declared| {
                let repository = ocx_oci::Repository::from(declared.identifier.as_identifier());
                ClosureEdge {
                    identifier: installed
                        .get(&repository)
                        .copied()
                        .unwrap_or(&declared.identifier)
                        .clone(),
                    visibility: declared.visibility,
                    name: declared.name(),
                }
            })
            .collect();
        rows.push(PatchPackage {
            key,
            identifier: identifier.clone(),
            dependencies,
            entrypoints: metadata
                .entrypoints()
                .map(|entrypoints| entrypoints.names().map(ToString::to_string).collect())
                .unwrap_or_default(),
        });
    }
    Ok(rows)
}

/// The fields one composition gives every record built from it.
struct RecordBase {
    platform: serde_json::Map<String, serde_json::Value>,
    packages: Vec<PackageRow>,
    env: Vec<EnvVarAttribution>,
    entrypoints: Vec<NameAttribution>,
}

impl RecordBase {
    /// The record of the launcher at `self_path`; the writer fills `unset`.
    fn record(&self, self_path: String, command: String, args: Vec<String>) -> DirectRecord {
        DirectRecord {
            kind: LaunchKind::Direct,
            schema_version: ocx_launch::launch::SCHEMA_VERSION,
            platform: self.platform.clone(),
            self_path,
            command,
            args,
            unset: Vec::new(),
            packages: self.packages.clone(),
            env: self.env.clone(),
            entrypoints: self.entrypoints.clone(),
        }
    }
}

impl RecordWriter<'_> {
    /// The record fields of `composition`, its list separators settled as `ocx exec` settles them.
    ///
    /// A dependency a `${deps.NAME.installPath}` key may name is listed after the composition's packages when the
    /// composition did not admit it: it carries no rows, only the directory the key renders to.
    fn base(
        &self,
        mut composition: VendorComposition,
        patches: Option<&VendorPatchSet>,
    ) -> Result<RecordBase, VendorError> {
        // `ocx exec` settles separators over the composition and its overlay as one run of rows.
        reconcile_list_separators(composition.rows.iter_mut().chain(composition.overlay_rows.iter_mut()))?;
        let mut listed: Vec<(PinnedPackageRef, PackageRow)> = Vec::new();
        for identifier in &composition.packages {
            listed.push((identifier.strip_advisory(), self.package_row(identifier)?));
        }
        // The overlay's packages follow the base's, in the composer's emission order: a record's rows are
        // grouped in `packages` order.
        for package in self.overlay_packages(&composition, patches) {
            if !listed.iter().any(|(known, _)| *known == package.key) {
                listed.push((package.key.clone(), self.package_row(&package.identifier)?));
            }
        }
        for named in self.named_dependencies(composition.rows.iter().chain(&composition.overlay_rows)) {
            let key = named.strip_advisory();
            if !listed.iter().any(|(known, _)| *known == key) {
                listed.push((key, self.package_row(&named)?));
            }
        }
        let name_of = |package: &PinnedPackageRef| {
            let key = package.strip_advisory();
            listed
                .iter()
                .find(|(known, _)| *known == key)
                .map(|(_, row)| row.identifier.clone())
        };
        let mut packages = Vec::with_capacity(listed.len());
        for (key, row) in &listed {
            let dependencies = self.dependencies_of(key).unwrap_or_default();
            packages.push(PackageRow {
                dependencies: dependencies
                    .iter()
                    .map(|edge| DependencyRow {
                        identifier: name_of(&edge.identifier).unwrap_or_else(|| edge.identifier.to_string()),
                        visibility: edge.visibility.to_string(),
                        name: edge.name.to_string(),
                    })
                    .collect(),
                ..row.clone()
            });
        }
        let env = composition
            .rows
            .into_iter()
            .chain(composition.overlay_rows)
            .map(|row| EnvVarAttribution {
                package: row.package.as_ref().and_then(name_of),
                key: row.key,
                kind: row.kind,
                separator: row.separator,
                value: Some(row.value),
            })
            .collect();
        let mut entrypoints = Vec::new();
        for package in &composition.entrypoint_packages {
            let key = package.strip_advisory();
            let names: Vec<String> = match self.node(&key) {
                Some(node) => node.entrypoints.iter().map(ToString::to_string).collect(),
                None => self
                    .patch_packages
                    .iter()
                    .find(|patch| patch.key == key)
                    .map(|patch| patch.entrypoints.clone())
                    .unwrap_or_default(),
            };
            entrypoints.extend(names.into_iter().map(|name| NameAttribution {
                name,
                package: name_of(package),
            }));
        }
        Ok(RecordBase {
            platform: self.platform_object.clone(),
            packages,
            env,
            entrypoints,
        })
    }

    /// The patch packages of `patches` that `composition` overlays, in the order its projection emits them, then any
    /// other package of the set.
    ///
    /// The launcher applies each package's entry-point directory at the package's position, so this order decides
    /// which of two commands of one name leads on `PATH`, as it does under `ocx exec`.
    ///
    /// Empty for a composition with no companion, so the record of an entry point none matched lists none.
    fn overlay_packages(
        &self,
        composition: &VendorComposition,
        patches: Option<&VendorPatchSet>,
    ) -> Vec<&PatchPackage> {
        let Some(patches) = patches.filter(|_| !composition.companions.is_empty()) else {
            return Vec::new();
        };
        let ours: Vec<PinnedPackageRef> = patch_packages(patches).map(PinnedPackageRef::strip_advisory).collect();
        let emitted = composition
            .overlay_packages
            .iter()
            .map(PinnedPackageRef::strip_advisory)
            .collect::<Vec<_>>();
        let mut ordered: Vec<&PatchPackage> = Vec::with_capacity(ours.len());
        for key in emitted.iter().chain(&ours) {
            if let Some(package) = self.patch_packages.iter().find(|package| package.key == *key)
                && ours.contains(key)
                && !ordered.iter().any(|known| known.key == *key)
            {
                ordered.push(package);
            }
        }
        ordered
    }

    /// The declared edges of `key`, a tag-free identifier: a closure node's, else a patch package's.
    fn dependencies_of(&self, key: &PinnedPackageRef) -> Option<&[ClosureEdge]> {
        self.node(key).map(|node| node.dependencies.as_slice()).or_else(|| {
            self.patch_packages
                .iter()
                .find(|package| package.key == *key)
                .map(|package| package.dependencies.as_slice())
        })
    }

    /// The vendored dependencies a row's value names through `${deps.NAME.installPath}`, in row order, once each.
    ///
    /// The launcher renders the key against the declaring package's dependency of that name, so the dependency must be
    /// a listed package even when the composition did not admit it. Nothing else is named, so nothing else is listed.
    fn named_dependencies<'rows>(
        &self,
        rows: impl Iterator<Item = &'rows ocx_package::metadata::env::entry::Entry>,
    ) -> Vec<PinnedPackageRef> {
        let mut named: Vec<PinnedPackageRef> = Vec::new();
        for row in rows {
            let Some(declaring) = row
                .package
                .as_ref()
                .and_then(|package| self.dependencies_of(&package.strip_advisory()))
            else {
                continue;
            };
            // A value that does not scan is refused by the record's own validation; it names nothing here.
            let Ok(segments) = scan(&row.value) else { continue };
            for segment in segments {
                let Segment::Token(Token {
                    shape: TokenShape::Dep { name },
                    ..
                }) = segment
                else {
                    continue;
                };
                let Some(edge) = declaring.iter().find(|edge| edge.name == name) else {
                    continue;
                };
                if self.selection.keys.contains_key(&edge.identifier.digest())
                    && !named.iter().any(|known| known.digest() == edge.identifier.digest())
                {
                    named.push(edge.identifier.clone());
                }
            }
        }
        named
    }

    /// `identifier`'s row with its vendored directories; dependencies are filled by [`Self::base`].
    fn package_row(&self, identifier: &PinnedPackageRef) -> Result<PackageRow, VendorError> {
        let content_dir = VendorLayout::relative_content_dir(key_of(&self.selection.keys, &identifier.digest())?);
        let entrypoints_dir = self
            .tree
            .packages
            .iter()
            .find(|package| package.content_dir.to_wire() == content_dir)
            .and_then(|package| package.entrypoints_dir.as_ref().map(RelativePath::to_wire));
        Ok(PackageRow {
            identifier: identifier.to_string(),
            content_dir,
            entrypoints_dir,
            dependencies: Vec::new(),
        })
    }

    /// The closure node of `key`, a tag-free identifier.
    fn node(&self, key: &PinnedPackageRef) -> Option<&ClosureNode> {
        self.selection
            .closures
            .surface
            .iter()
            .find(|node| node.identifier.strip_advisory() == *key)
    }

    /// Writes `<dir>/NAME` and its record per entry point of `package`, composed on the package's private surface as
    /// `ocx launcher exec` composes it, starting the entry point's dispatch command.
    async fn write_entrypoints(&self, package: &VendorPackage, dir: &str) -> Result<(), VendorError> {
        let content_dir = package.content_dir.to_wire();
        let is_package = |identifier: &PinnedPackageRef| {
            key_of(&self.selection.keys, &identifier.digest())
                .is_ok_and(|key| VendorLayout::relative_content_dir(key) == content_dir)
        };
        let patched = self.selection.entry_patches.iter().find(|entry| is_package(&entry.key));
        let (root, set) = match patched {
            Some(entry) => (Arc::clone(&entry.root), Some(&entry.set)),
            None => {
                let Some(node) = self
                    .selection
                    .closures
                    .surface
                    .iter()
                    .find(|node| is_package(&node.identifier))
                else {
                    return Ok(());
                };
                (
                    entrypoint_root(self.manager, &self.roots, node, self.platform).await?,
                    None,
                )
            }
        };
        let Some(entries) = root.metadata().entrypoints() else {
            return Ok(());
        };
        let composition = self
            .manager
            .compose_vendor_entrypoint(&root, self.selection.keys.clone(), set)
            .await
            .map_err(VendorError::Package)?;
        let base = self.base(composition, set)?;
        let key = key_of(&self.selection.keys, &root.identifier().digest())?;
        // Empty dependency contexts: the `EntryPointArgs` usage refuses `${deps.*}` before it is looked up.
        let no_dependencies = HashMap::new();
        let resolver = TemplateResolver::new(Path::new(""), &no_dependencies).usage(Usage::EntryPointArgs);
        let mut records: HashMap<String, DirectRecord> = HashMap::new();
        for (name, entry) in entries.iter() {
            let mut args = Vec::with_capacity(entry.args().len());
            for arg in entry.args() {
                let kept = resolver.resolve_keeping_path_keys(arg).map_err(|source| {
                    crate::Error::from(ocx_package::error::Error::EntrypointArgInterpolation {
                        entrypoint: name.to_string(),
                        arg: arg.clone(),
                        source,
                    })
                })?;
                args.push(kept);
            }
            let command = entries.dispatch_command(name.as_str()).to_owned();
            let self_path = VendorLayout::relative_entrypoint_launcher(key, name.as_str(), false);
            records.insert(name.to_string(), base.record(self_path, command, args));
        }
        crate::launcher::generate_direct(entries, &self.layout.resolve(dir), self.blob, self.windows, &|name| {
            records
                .get(name)
                .cloned()
                .ok_or_else(|| VendorError::PathUnrepresentable {
                    path: format!("{dir}/{name}"),
                })
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use ocx_exit::{ClassifyExitCode, ExitCode};
    use ocx_project::LockedTool;

    use super::super::patch_discovery::PatchDiscoveryMode;

    use super::*;

    #[test]
    fn output_not_empty_is_a_usage_error_with_its_slug() {
        let error = VendorError::OutputNotEmpty {
            path: PathBuf::from("/out"),
        };
        assert_eq!(error.classify(), Some(ExitCode::UsageError));
        assert_eq!(
            error.to_string(),
            "vendor output '/out' exists and is not an empty directory; name a new or empty directory"
        );
    }

    #[test]
    fn an_unrepresentable_path_is_a_data_error() {
        let path = VendorError::PathUnrepresentable { path: "/x".into() };
        assert_eq!(path.classify(), Some(ExitCode::DataError));
    }

    // ── Selection half: closure, shared platforms, trust ─────────────────────

    use ocx_index::{ChainMode, Index, LocalConfig, LocalIndex};
    use ocx_oci::Algorithm;
    use ocx_oci::media_type::MEDIA_TYPE_PACKAGE_METADATA_V1;
    use ocx_store::file_structure::FileStructure;

    use crate::test_support::manifest_source::FakeManifestSource;

    const REGISTRY: &str = "example.com";
    const ABSENT_CHILD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn linux_amd64() -> Platform {
        "linux/amd64".parse().expect("platform")
    }

    fn manager_over(root: &Path, source: impl ocx_index::IndexImpl + 'static) -> PackageManager {
        manager_with_client(root, source, None)
    }

    /// [`manager_over`] with `client` as its registry connection.
    fn manager_with_client(
        root: &Path,
        source: impl ocx_index::IndexImpl + 'static,
        client: Option<ocx_oci::Client>,
    ) -> PackageManager {
        let fs = FileStructure::with_root(root.to_path_buf());
        // As the CLI wires it: a fetched blob is kept in the home, which the closure read depends on.
        let index = Index::from_chained_with_content_store(
            LocalIndex::new(LocalConfig {
                index_store: ocx_index::IndexStore::machine_local(&fs),
            }),
            vec![Index::from_impl(source)],
            ChainMode::Default,
            fs.blobs.clone(),
        );
        PackageManager::new(fs, index, client, REGISTRY)
    }

    /// Registers a flat package manifest and its config blob; returns the manifest digest.
    fn register_leaf(source: FakeManifestSource, dependencies: serde_json::Value) -> (FakeManifestSource, Digest) {
        register_package(
            source,
            serde_json::json!({
                "type": "bundle", "version": 1, "dependencies": dependencies, "entrypoints": {},
                "env": [{"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public"}],
            }),
        )
    }

    /// Registers a flat package manifest over the metadata `config`; returns the manifest digest.
    fn register_package(source: FakeManifestSource, config: serde_json::Value) -> (FakeManifestSource, Digest) {
        register_package_typed(source, config, "")
    }

    /// [`register_package`] with `artifact_type` spelled in the manifest, so a pull of it succeeds.
    fn register_package_typed(
        source: FakeManifestSource,
        config: serde_json::Value,
        artifact_type: &str,
    ) -> (FakeManifestSource, Digest) {
        let config = config.to_string();
        let config_digest = Algorithm::Sha256.hash(config.as_bytes());
        let manifest = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json",{artifact_type}"config":{{"mediaType":"{MEDIA_TYPE_PACKAGE_METADATA_V1}","digest":"{config_digest}","size":{size}}},"layers":[]}}"#,
            size = config.len(),
            artifact_type = if artifact_type.is_empty() {
                String::new()
            } else {
                format!(r#""artifactType":"{artifact_type}","#)
            },
        );
        let digest = Algorithm::Sha256.hash(manifest.as_bytes());
        let source = source
            .with(&digest.to_string(), manifest.as_bytes())
            .with_blob(&config_digest.to_string(), config.as_bytes());
        (source, digest)
    }

    /// The image index document offering `platforms`; the first platform's leaf is real.
    fn index_document(leaf: &Digest, platforms: &[(&str, &str)]) -> String {
        let entries: Vec<String> = platforms
            .iter()
            .enumerate()
            .map(|(position, (os, arch))| {
                let digest = if position == 0 { leaf.to_string() } else { format!("sha256:{ABSENT_CHILD}") };
                format!(
                    r#"{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{digest}","size":1,"platform":{{"os":"{os}","architecture":"{arch}"}}}}"#
                )
            })
            .collect();
        format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[{}]}}"#,
            entries.join(",")
        )
    }

    /// Registers the tag `tag` as an image index offering `platforms`; the first platform's leaf is real.
    fn register_index(
        source: FakeManifestSource,
        tag: &str,
        leaf: &Digest,
        platforms: &[(&str, &str)],
    ) -> FakeManifestSource {
        source.with(tag, index_document(leaf, platforms).as_bytes())
    }

    fn package(repository: &str, tag: &str) -> PackageRef {
        PackageRef::new_registry(repository, REGISTRY).clone_with_tag(tag)
    }

    /// A manifest-only request for `packages`, each named as its identifier spells it.
    fn packages_request(packages: Vec<PackageRef>, platform: Platform) -> VendorRequest {
        VendorRequest {
            output: PathBuf::from("/out"),
            platform,
            selection: VendorSelection::Packages(
                packages
                    .into_iter()
                    .map(|package| (package.to_string(), package))
                    .collect(),
            ),
            env: Vec::new(),
            manifest_only: true,
            link_modes: LinkModes {
                symlink: ocx_package::vendor::LinkMode::Keep,
                hardlink: ocx_package::vendor::LinkMode::Keep,
            },
            patches: VendorPatches::Off,
        }
    }

    fn project_request(selection: VendorSelection, platform: Platform) -> VendorRequest {
        VendorRequest {
            selection,
            ..packages_request(Vec::new(), platform)
        }
    }

    /// A selected package brings the dependency its edge admits, root last.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_selection_brings_its_dependency_closure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, dependency) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let edge = serde_json::json!([{
            "identifier": format!("{REGISTRY}/dep@{dependency}"), "visibility": "public", "name": "dep",
        }]);
        let (source, root) = register_leaf(source, edge);
        let manager = manager_over(dir.path(), register_index(source, "1.0", &root, &[("linux", "amd64")]));

        let selection = select(&manager, &packages_request(vec![package("tool", "1.0")], linux_amd64()))
            .await
            .expect("the selection reads");

        let selected = &selection.closures.roots[0];
        assert_eq!(
            selection.reports[0].name, "example.com/tool:1.0",
            "a package named on the command line is reported as typed"
        );
        assert_eq!(selected.pinned.digest(), root, "the leaf the index resolved to");
        let nodes = selection.closures.nodes(selected);
        let digests: Vec<_> = nodes.iter().map(|node| node.identifier.digest()).collect();
        assert_eq!(digests, [dependency, root], "the dependency, then the root");
        assert!(nodes[1].is_root);
        assert!(
            super::super::inspect::admitted_on_surface(&nodes[0], false),
            "the public edge is admitted by the rule `ocx env` applies"
        );
    }

    /// Design § 5.2 is silent on the package tier: a package with no leaf for `-p` keeps the resolution error (79).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_package_without_a_leaf_for_the_platform_keeps_the_resolution_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, leaf) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let manager = manager_over(dir.path(), register_index(source, "1.0", &leaf, &[("linux", "amd64")]));
        let windows: Platform = "windows/amd64".parse().expect("platform");

        let error = select(&manager, &packages_request(vec![package("tool", "1.0")], windows))
            .await
            .expect_err("no windows leaf");
        assert_eq!(error.classify(), Some(ExitCode::NotFound), "{error:?}");

        // Control: the platform the index offers resolves.
        select(&manager, &packages_request(vec![package("tool", "1.0")], linux_amd64()))
            .await
            .expect("linux leaf");
    }

    /// What `ocx exec` selects for one default-group tool: `select_tool_set` over a config and the lock that binds it.
    fn project_selection(name: &str, leaves: &[(&str, &Digest)]) -> VendorSelection {
        let declared = PackageRef::new_registry(name, REGISTRY).clone_with_tag("1.0");
        let config =
            ocx_project::ProjectConfig::from_parts(BTreeMap::from([(name.to_owned(), declared)]), BTreeMap::new());
        let lock = ocx_project::ProjectLock {
            metadata: ocx_project::LockMetadata {
                lock_version: ocx_project::LockVersion::V3,
                declaration_hash_version: 1,
                declaration_hash: config.declaration_hash_cached().to_owned(),
                generated_by: "ocx test".into(),
                generated_at: "2026-04-24T00:00:00Z".into(),
            },
            tools: vec![LockedTool {
                declared: None,
                name: name.to_owned(),
                group: "default".to_owned(),
                repository: ocx_oci::Repository::new(REGISTRY, name),
                platforms: leaves
                    .iter()
                    .map(|(platform, digest)| ((*platform).to_owned(), (*digest).clone()))
                    .collect(),
            }],
            locked_self: None,
        };
        let groups = vec!["default".to_owned()];
        let selected = ocx_project::select_tool_set(&config, Some(&lock), &groups, &[], None)
            .expect("the lock binds")
            .tools;
        VendorSelection::Project { selected, groups }
    }

    /// A platform outside the lock's keys is refused with the project tier's own `no_host_platform_manifest` (78), before the network.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_platform_outside_the_lock_is_refused_with_no_host_leaf() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, leaf) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let manager = manager_over(dir.path(), source);
        let windows: Platform = "windows/amd64".parse().expect("platform");
        let selection = project_selection("cmake", &[("linux/amd64", &leaf)]);

        let error = select(&manager, &project_request(selection.clone(), windows))
            .await
            .expect_err("no windows leaf");
        assert_eq!(error.classify(), Some(ExitCode::ConfigError), "{error:?}");

        // Control: the platform the lock holds resolves, under the declaration's tag, as a bound tool.
        let selected = select(&manager, &project_request(selection, linux_amd64()))
            .await
            .expect("linux leaf");
        let root = &selected.closures.roots[0];
        assert_eq!(
            selected.reports[0].name, "cmake",
            "a bound tool is reported by its binding"
        );
        assert_eq!(root.requested.tag(), Some("1.0"));
        assert_eq!(root.requested.digest(), Some(leaf));
    }

    /// A lock holding only `windows/amd64` selects for it on any host.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_foreign_only_lock_selects_for_its_platform() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, leaf) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let manager = manager_over(dir.path(), source);
        let windows: Platform = "windows/amd64".parse().expect("platform");
        let selection = project_selection("cmake", &[("windows/amd64", &leaf)]);

        let selected = select(&manager, &project_request(selection, windows))
            .await
            .expect("the foreign leaf selects");

        assert_eq!(selected.closures.roots[0].pinned.digest(), leaf);
    }

    /// The manifest-only path runs the auto-verify hook; `required` with no publisher refuses it.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_manifest_only_path_runs_auto_verify() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, leaf) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let source = register_index(source, "1.0", &leaf, &[("linux", "amd64")]);
        let manager = manager_over(dir.path(), source);
        let request = packages_request(vec![package("tool", "1.0")], linux_amd64());

        select(&manager, &request)
            .await
            .expect("control: no verify hook, no refusal");

        let error = select(
            &manager.clone().with_auto_verify(Some(verifier(dir.path(), "required"))),
            &request,
        )
        .await
        .expect_err("`required` with no publisher refuses");

        // The refusal the install path raises, carried whole: the CLI's chain walk classifies it 81.
        let VendorError::Package(crate::Error::ResolveFailed(failures)) = &error else {
            panic!("expected a resolve failure, got {error:?}");
        };
        assert!(
            matches!(
                failures[0].kind,
                PackageErrorKind::Internal(crate::Error::Rounds(
                    crate::tasks::signer_rounds::RoundsError::PublishersRequired { .. }
                ))
            ),
            "{error:?}"
        );
    }

    /// An offline auto-verify hook over `REGISTRY` with `signatures = "<signatures>"`, or none configured when empty.
    fn verifier(state: &Path, signatures: &str) -> crate::AutoVerify {
        verifier_for(state, REGISTRY, signatures)
    }

    /// [`verifier`] over `registry`.
    fn verifier_for(state: &Path, registry: &str, signatures: &str) -> crate::AutoVerify {
        let config = if signatures.is_empty() {
            String::new()
        } else {
            format!("[registries.\"{registry}\"]\nsignatures = \"{signatures}\"\n")
        };
        crate::AutoVerify::new(crate::AutoVerifyInput {
            operator_policies: Vec::new(),
            project_policies: Vec::new(),
            config: toml::from_str(&config).expect("config"),
            registry_client: ocx_oci::Client::with_transport(Box::new(
                ocx_oci::client::test_transport::StubTransport::new(
                    ocx_oci::client::test_transport::StubTransportData::new(),
                ),
            )),
            rekor_url: "http://127.0.0.1:3000".parse().expect("url"),
            offline: true,
            state: ocx_store::file_structure::StateStore::new(state.join("state")),
            sigstore_trust: None,
            home_trusted_root: None,
            user_opted_out: false,
        })
    }

    /// A source that declares publishers for the one repository `declares` names, as a fetched index root does.
    #[derive(Clone)]
    struct DeclaringSource {
        source: FakeManifestSource,
        /// `(registry, repository)`; a pair no package has declares nothing.
        declares: (&'static str, &'static str),
    }

    #[async_trait::async_trait]
    impl ocx_index::IndexImpl for DeclaringSource {
        async fn list_repositories(&self, registry: &str) -> ocx_index::error::Result<Vec<String>> {
            self.source.list_repositories(registry).await
        }
        async fn list_tags(&self, identifier: &PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
            self.source.list_tags(identifier).await
        }
        async fn fetch_manifest(
            &self,
            identifier: &PackageRef,
            op: ocx_index::IndexOperation,
        ) -> ocx_index::error::Result<Option<(Digest, ocx_oci::Manifest)>> {
            self.source.fetch_manifest(identifier, op).await
        }
        async fn fetch_manifest_digest(
            &self,
            identifier: &PackageRef,
            op: ocx_index::IndexOperation,
        ) -> ocx_index::error::Result<Option<Digest>> {
            self.source.fetch_manifest_digest(identifier, op).await
        }
        async fn fetch_blob(&self, blob_ref: &PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
            self.source.fetch_blob(blob_ref).await
        }
        async fn fetch_manifest_raw_bytes(
            &self,
            identifier: &PackageRef,
        ) -> ocx_index::error::Result<Option<(Vec<u8>, Digest, ocx_oci::Manifest)>> {
            self.source.fetch_manifest_raw_bytes(identifier).await
        }
        async fn declared_publishers(
            &self,
            identifier: &PackageRef,
        ) -> ocx_index::error::Result<ocx_index::DeclaredPublishers> {
            if (identifier.registry(), identifier.repository()) != self.declares {
                return Ok(ocx_index::DeclaredPublishers::Undeclared);
            }
            Ok(ocx_index::DeclaredPublishers::Declared(serde_json::json!([{
                "kind": "keyless", "identity": "publisher@example.com",
                "oidc_issuer": "https://issuer.example.com",
            }])))
        }
        fn serves_registry(&self, registry: &str) -> bool {
            registry == REGISTRY || registry == self.declares.0
        }
        fn source_kind(&self) -> ocx_index::SourceKind {
            ocx_index::SourceKind::Published
        }
        fn box_clone(&self) -> Box<dyn ocx_index::IndexImpl> {
            Box::new(self.clone())
        }
    }

    /// A package reached both as a pinned dependency and as a tagged root still runs the publisher check its tag
    /// owes, whichever the closure walk meets first.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tagged_root_is_verified_though_it_is_also_a_pinned_dependency() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, dependency) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let edge = serde_json::json!([{
            "identifier": format!("{REGISTRY}/dep@{dependency}"), "visibility": "public", "name": "dep",
        }]);
        let (source, tool) = register_leaf(source, edge);
        let source = register_index(source, "1.0", &tool, &[("linux", "amd64")]);
        let source = DeclaringSource {
            source: register_index(source, "dep-1.0", &dependency, &[("linux", "amd64")]),
            declares: (REGISTRY, "dep"),
        };
        let verifying = manager_over(dir.path(), source).with_auto_verify(Some(verifier(dir.path(), "")));
        let tagged_dep = || package("dep", "dep-1.0");

        select(
            &verifying,
            &packages_request(vec![package("tool", "1.0")], linux_amd64()),
        )
        .await
        .expect("control: a pinned dependency declares nothing, so the dependency alone passes");
        select(&verifying, &packages_request(vec![tagged_dep()], linux_amd64()))
            .await
            .expect_err("control: the tagged request adopts the declared publishers and finds no signature");

        for (order, roots) in [
            ("dependency first", vec![package("tool", "1.0"), tagged_dep()]),
            ("tagged root first", vec![tagged_dep(), package("tool", "1.0")]),
        ] {
            select(&verifying, &packages_request(roots, linux_amd64()))
                .await
                .expect_err(&format!("{order}: the tagged root's publisher check must run"));
        }
    }

    /// A vendor run into an absent directory writes its manifest, normalised, and nothing else.
    #[tokio::test]
    async fn vendor_manifest_only_writes_manifest_json() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fs = ocx_store::file_structure::FileStructure::with_root(tmp.path().join("home"));
        let index = ocx_index::Index::from_chained(
            ocx_index::LocalIndex::new(ocx_index::LocalConfig {
                index_store: ocx_index::IndexStore::new(tmp.path().join("home/index")),
            }),
            vec![],
            ocx_index::ChainMode::Offline,
        );
        let manager = PackageManager::new(fs, index, None, "localhost:5000");
        let output = tmp.path().join("out");
        let outcome = manager
            .vendor(VendorRequest {
                output: output.clone(),
                ..packages_request(Vec::new(), Platform::any())
            })
            .await
            .expect("vendor writes a manifest");
        assert!(outcome.manifest_path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let metadata = std::fs::metadata(&outcome.manifest_path).expect("metadata");
            assert_eq!(metadata.permissions().mode() & 0o777, 0o644, "manifest mode");
            let epoch = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(315_532_800);
            assert_eq!(metadata.modified().expect("mtime"), epoch, "manifest mtime");
        }
        assert_eq!(outcome.content, VendorContent::Absent);
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&outcome.manifest_path).expect("manifest")).expect("json");
        assert_eq!(written["schema_version"], 1);
        assert!(
            written.get("vendor").is_none(),
            "--manifest-only writes no vendor object: {written}"
        );
        let entries: Vec<_> = std::fs::read_dir(&output)
            .expect("output")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(entries, ["manifest.json"]);
    }

    // ── Document half: the manifest from the selection alone ─────────────────

    /// A dependency with a `PATH` entry, and a root declaring a binary, an entry point and a constant, both public.
    fn registered_tool() -> (FakeManifestSource, Digest, Digest) {
        registered_tool_on(("linux", "amd64"))
    }

    /// [`registered_tool`] with the index offering `platform`.
    fn registered_tool_on(platform: (&str, &str)) -> (FakeManifestSource, Digest, Digest) {
        let (source, dependency) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let (source, root) = register_package(
            source,
            serde_json::json!({
                "type": "bundle", "version": 1, "binaries": ["cmake"], "entrypoints": {"hello": {}},
                "dependencies": [{"identifier": format!("{REGISTRY}/dep@{dependency}"), "visibility": "public", "name": "dep"}],
                "env": [
                    {"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public"},
                    {"key": "CMAKE_ROOT", "type": "constant", "value": "${installPath}/share/cmake", "visibility": "public"},
                ],
            }),
        );
        (register_index(source, "1.0", &root, &[platform]), dependency, root)
    }

    async fn manifest_of(manager: &PackageManager, request: &VendorRequest) -> (Selection, VendorManifest) {
        manifest_with_blob(manager, request, true).await
    }

    async fn manifest_with_blob(
        manager: &PackageManager,
        request: &VendorRequest,
        has_blob: bool,
    ) -> (Selection, VendorManifest) {
        let mut selection = select(manager, request).await.expect("the selection reads");
        let reports = std::mem::take(&mut selection.reports);
        let manifest = build_manifest(request, &selection, reports, &|_| has_blob).expect("the manifest builds");
        (selection, manifest)
    }

    /// The manifest as JSON, the shape a reader sees.
    fn json_of(manifest: &VendorManifest) -> serde_json::Value {
        serde_json::to_value(manifest).expect("the manifest serializes")
    }

    fn launcher_names(manifest: &VendorManifest) -> Vec<&str> {
        manifest
            .vendor
            .as_ref()
            .expect("a full run lists launchers")
            .launchers
            .iter()
            .map(|launcher| launcher.name.as_str())
            .collect()
    }

    fn closure_node(digest: &Digest) -> ClosureNode {
        ClosureNode {
            identifier: PinnedPackageRef::try_from(
                PackageRef::new_registry(REGISTRY, "tool").clone_with_digest(digest.clone()),
            )
            .expect("pinned identifier"),
            config_digest: digest.clone(),
            effective_visibility: None,
            binaries: None,
            entrypoints: Vec::new(),
            env: Vec::new(),
            integrations: Vec::new(),
            dependencies: Vec::new(),
            is_root: true,
        }
    }

    /// Two digests sharing their first 16 hex characters are refused as `vendor_path_unrepresentable`, naming both.
    #[test]
    fn two_packages_sharing_a_directory_name_are_unrepresentable_naming_both_digests() {
        let first = Digest::Sha256(format!("{}{}", "ab".repeat(8), "0".repeat(48)));
        let second = Digest::Sha256(format!("{}{}", "ab".repeat(8), "1".repeat(48)));

        let error = package_keys_of(&[closure_node(&first), closure_node(&second)], None).expect_err("a shared name");

        let VendorError::PathUnrepresentable { path } = &error else {
            panic!("{error:?}");
        };
        assert!(
            path.contains(&first.to_string()) && path.contains(&second.to_string()),
            "{path}"
        );
        assert_eq!(error.classify(), Some(ExitCode::DataError));
    }

    fn package_key(digest: &Digest) -> PackageKey {
        VendorLayout::package_keys([digest]).expect("one key")[digest].clone()
    }

    /// Without `schema_version` and `vendor`, the manifest is the report `ocx package inspect --resolve --closure`
    /// builds for the same selection and `--env` entries; the top-level `env` is reported verbatim.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_manifest_is_the_inspect_report_of_the_selection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, dependency, _) = registered_tool();
        let manager = manager_over(dir.path(), source);
        let mut request = packages_request(vec![package("tool", "1.0")], linux_amd64());
        request.manifest_only = false;
        request.env = vec![Entry {
            key: "CI".to_owned(),
            value: "1".to_owned(),
            kind: ocx_package::metadata::env::modifier::ModifierKind::Constant,
            separator: None,
            package: None,
        }];

        let (_, manifest) = manifest_of(&manager, &request).await;

        let identifier = package("tool", "1.0");
        let results = manager
            .inspect_all(
                vec![identifier.clone()],
                linux_amd64(),
                InspectOptions {
                    resolve: true,
                    closure: true,
                },
            )
            .await
            .expect("inspect");
        let entries = results
            .into_iter()
            .map(|result| {
                crate::report::package_inspect(identifier.to_string(), identifier.clone(), linux_amd64(), result)
            })
            .collect::<Result<_, _>>()
            .expect("report");
        let report = InspectReport::new(Some(&linux_amd64()), entries, crate::report::env_entries(&request.env));
        let mut written = json_of(&manifest);
        let object = written.as_object_mut().expect("an object");
        assert_eq!(object.remove("schema_version"), Some(serde_json::json!(1)));
        assert!(
            object.remove("vendor").is_some(),
            "a full run carries the vendor object"
        );
        assert_eq!(written, serde_json::to_value(&report).expect("report json"));
        assert_eq!(
            written["env"][0]["key"], "CI",
            "the request's env is the report's top-level env"
        );
        // Control: a different selection breaks the equality.
        let dependency = PackageRef::new_registry("dep", REGISTRY).clone_with_digest(dependency);
        let (_, other) = manifest_of(&manager, &packages_request(vec![dependency], linux_amd64())).await;
        assert_ne!(json_of(&other)["packages"], written["packages"]);
    }

    /// The launcher rows name `l/NAME` and its record, and the root keeps the full resolution chain, index first.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_manifest_lists_record_paths_and_the_selecting_index() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, _, root) = registered_tool();
        let manager = manager_over(dir.path(), source);
        let mut request = packages_request(vec![package("tool", "1.0")], linux_amd64());
        request.manifest_only = false;
        let (_, manifest) = manifest_of(&manager, &request).await;
        let index = Algorithm::Sha256.hash(index_document(&root, &[("linux", "amd64")]).as_bytes());

        let launchers: Vec<_> = manifest
            .vendor
            .as_ref()
            .expect("vendor object")
            .launchers
            .iter()
            .map(|row| {
                (
                    row.name.as_str(),
                    row.launcher_path.to_wire(),
                    row.record_path.to_wire(),
                )
            })
            .collect();
        assert_eq!(
            launchers,
            [
                ("cmake", "l/cmake".to_owned(), "l/cmake.launch".to_owned()),
                ("hello", "l/hello".to_owned(), "l/hello.launch".to_owned())
            ]
        );
        let chain = &json_of(&manifest)["packages"][0]["resolution"]["chain"];
        assert_eq!(chain[0]["role"], "image_index", "{chain}");
        assert_eq!(chain[0]["digest"], index.to_string());
        let digests: Vec<_> = chain
            .as_array()
            .expect("chain")
            .iter()
            .map(|blob| blob["digest"].clone())
            .collect();
        assert!(digests.contains(&serde_json::json!(root.to_string())), "{chain}");
    }

    /// A platform-manifest identifier skips the index, so the chain starts at the manifest.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_root_named_by_its_platform_manifest_has_no_index_digest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, leaf) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let manager = manager_over(dir.path(), source);
        let pinned = PackageRef::new_registry("tool", REGISTRY).clone_with_digest(leaf.clone());
        let request = packages_request(vec![pinned], linux_amd64());

        let (_, manifest) = manifest_of(&manager, &request).await;

        let chain = json_of(&manifest)["packages"][0]["resolution"]["chain"].clone();
        let roles: Vec<_> = chain
            .as_array()
            .expect("chain")
            .iter()
            .map(|blob| blob["role"].clone())
            .collect();
        assert!(!roles.contains(&serde_json::json!("index")), "{chain}");
        assert_eq!(chain[0]["digest"], leaf.to_string());
    }

    /// `record_path` is exactly the file the writers place beside each launcher, on a Windows target too.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_record_path_is_the_file_the_writers_place() {
        for platform in [("linux", "amd64"), ("windows", "amd64")] {
            let dir = tempfile::tempdir().expect("tempdir");
            let (outcome, output, _) = vendored_on(dir.path(), platform, dependency_bundle(dependency_env()), |dep| {
                tool_bundle(dep, serde_json::json!([]), standard_env())
            })
            .await;
            outcome.expect("the full run writes");

            let manifest: serde_json::Value =
                serde_json::from_slice(&std::fs::read(output.join(MANIFEST_FILE)).expect("manifest")).expect("json");
            let launchers = manifest["vendor"]["launchers"].as_array().expect("launchers");
            // `tool` and the entry point `run`, both on the interface surface.
            assert_eq!(launchers.len(), 2, "{platform:?}: {launchers:?}");
            for row in launchers {
                for field in ["launcher_path", "record_path"] {
                    let path = row[field].as_str().expect("path");
                    assert!(output.join(path).is_file(), "{platform:?}: {field} {path}");
                }
            }
            let written = std::fs::read_dir(output.join(VendorLayout::relative_launcher_dir()))
                .expect("l")
                .count();
            assert_eq!(written, 4, "{platform:?}: each launcher and its record, nothing else");
        }
    }

    /// A binary name ending in `.launch` would be a launcher's record file: refused with 65 on every platform.
    ///
    /// Entry-point names cannot reach this: the metadata grammar already refuses a `.`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_name_ending_in_the_record_suffix_is_refused() {
        for name in ["cmake.launch", "cmake.LAUNCH"] {
            for platform in ["linux/amd64", "windows/amd64"] {
                let dir = tempfile::tempdir().expect("tempdir");
                let (source, root) = register_package(
                    FakeManifestSource::default(),
                    serde_json::json!({"type": "bundle", "version": 1, "binaries": [name], "entrypoints": {}, "env": []}),
                );
                let (os, arch) = platform.split_once('/').expect("platform");
                let manager = manager_over(dir.path(), register_index(source, "1.0", &root, &[(os, arch)]));
                // Manifest-only: the refusal precedes content, so both modes raise it.
                let request = packages_request(vec![package("tool", "1.0")], platform.parse().expect("platform"));
                let selection = select(&manager, &request).await.expect("the selection reads");

                let Err(error) = build_manifest(&request, &selection, Vec::new(), &|_| true) else {
                    panic!("{name} {platform}: the manifest built");
                };

                assert!(
                    matches!(error, VendorError::PathUnrepresentable { .. }),
                    "{name} {platform}: {error:?}"
                );
                assert_eq!(error.classify(), Some(ExitCode::DataError), "{name} {platform}");
            }
        }
    }

    /// Names equal after ASCII folding share one launcher and one record on a Windows or macOS target.
    #[tokio::test(flavor = "multi_thread")]
    async fn names_equal_after_folding_collapse_to_one_record_on_a_folding_target() {
        for (platform, expected) in [("linux/amd64", 2), ("windows/amd64", 1), ("darwin/arm64", 1)] {
            let dir = tempfile::tempdir().expect("tempdir");
            // One package cannot claim both spellings, so the root and its dependency each claim one.
            let (source, dependency) = register_package(
                FakeManifestSource::default(),
                serde_json::json!({"type": "bundle", "version": 1, "binaries": ["tool"], "entrypoints": {}, "env": []}),
            );
            let (source, root) = register_package(
                source,
                serde_json::json!({
                    "type": "bundle", "version": 1, "binaries": ["Tool"], "entrypoints": {}, "env": [],
                    "dependencies": [{"identifier": format!("{REGISTRY}/dep@{dependency}"), "visibility": "public", "name": "dep"}],
                }),
            );
            let (os, arch) = platform.split_once('/').expect("platform");
            let manager = manager_over(dir.path(), register_index(source, "1.0", &root, &[(os, arch)]));
            let mut request = packages_request(vec![package("tool", "1.0")], platform.parse().expect("platform"));
            request.manifest_only = false;

            let (_, manifest) = manifest_of(&manager, &request).await;

            let launchers = &manifest.vendor.as_ref().expect("vendor object").launchers;
            assert_eq!(launchers.len(), expected, "{platform}");
            let records: std::collections::BTreeSet<_> =
                launchers.iter().map(|row| row.record_path.to_wire()).collect();
            assert_eq!(records.len(), expected, "{platform}: every record is its own file");
        }
    }

    /// A package declaring an empty `binaries` list claims no name, the same as one declaring nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_empty_binaries_claim_is_not_a_declared_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, root) = register_package(
            FakeManifestSource::default(),
            serde_json::json!({"type": "bundle", "version": 1, "binaries": [], "env": []}),
        );
        let source = register_index(source, "1.0", &root, &[("linux", "amd64")]);
        let manager = manager_over(dir.path(), source);
        let mut request = packages_request(vec![package("tool", "1.0")], linux_amd64());
        request.manifest_only = false;

        let (_, manifest) = manifest_of(&manager, &request).await;

        assert!(launcher_names(&manifest).is_empty());
        // Control: a declared name is listed.
        let (source, _, _) = registered_tool();
        let (_, manifest) = manifest_of(&manager_over(&dir.path().join("other"), source), &request).await;
        assert_eq!(launcher_names(&manifest), ["cmake", "hello"]);
    }

    /// A platform with no launcher blob writes no launcher, so `vendor.launchers` is empty; the names stay in
    /// `closure.surface.interface`.
    #[tokio::test(flavor = "multi_thread")]
    async fn no_launcher_blob_leaves_launcher_path_out() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, _, _) = registered_tool();
        let manager = manager_over(dir.path(), source);
        let mut request = packages_request(vec![package("tool", "1.0")], linux_amd64());
        request.manifest_only = false;

        let (_, without) = manifest_with_blob(&manager, &request, false).await;
        let (_, with) = manifest_with_blob(&manager, &request, true).await;

        assert!(launcher_names(&without).is_empty());
        assert_eq!(launcher_names(&with), ["cmake", "hello"], "control: a blob lists both");
        let binaries = &json_of(&without)["packages"][0]["closure"]["surface"]["interface"]["binaries"];
        assert_eq!(binaries[0]["name"], "cmake", "{binaries}");
    }

    /// The bytes are the manifest and a newline, and equal on a second run.
    #[tokio::test(flavor = "multi_thread")]
    async fn manifest_only_writes_exactly_one_deterministic_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (source, _, _) = registered_tool();
        let manager = manager_over(&dir.path().join("home"), source);
        let request = packages_request(vec![package("tool", "1.0")], linux_amd64());
        let (_, manifest) = manifest_of(&manager, &request).await;

        let mut written = Vec::new();
        for run in ["first", "second"] {
            let output = dir.path().join(run);
            publish(&output, stage(&output).await.expect("stages"), &manifest)
                .await
                .expect("publishes");
            let entries: Vec<_> = std::fs::read_dir(&output)
                .expect("dir")
                .map(|e| e.expect("entry").file_name())
                .collect();
            assert_eq!(entries, [std::ffi::OsString::from("manifest.json")]);
            written.push(std::fs::read(output.join("manifest.json")).expect("read"));
        }

        assert_eq!(written[0], written[1]);
        assert_eq!(written[0].last(), Some(&b'\n'));
        let parsed: serde_json::Value = serde_json::from_slice(&written[0]).expect("parses back");
        assert_eq!(parsed, json_of(&manifest));
    }

    /// A non-empty `DIR` is refused before the selection reads anything.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_non_empty_output_is_refused_before_the_network() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manager = manager_over(&dir.path().join("home"), FakeManifestSource::default());
        let output = dir.path().join("out");
        std::fs::create_dir(&output).expect("dir");
        std::fs::write(output.join("keep"), "x").expect("file");
        let mut request = packages_request(vec![package("tool", "1.0")], linux_amd64());
        request.output = output.clone();

        let error = manager.vendor(request).await.expect_err("non-empty output");

        assert!(matches!(error, VendorError::OutputNotEmpty { .. }), "{error:?}");
        assert!(output.join("keep").is_file(), "DIR is left as it was");
    }

    async fn manifest_for_publish(dir: &Path) -> VendorManifest {
        let (source, _, _) = registered_tool();
        let manager = manager_over(&dir.join("home"), source);
        manifest_of(&manager, &packages_request(vec![package("tool", "1.0")], linux_amd64()))
            .await
            .1
    }

    /// A `DIR` that gained content after the early check is the user's output-not-empty refusal and stays as it was.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dir_that_gains_a_file_before_publish_is_refused_and_untouched() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manifest = manifest_for_publish(dir.path()).await;
        let output = dir.path().join("out");
        std::fs::create_dir(&output).expect("empty DIR passes the early check");
        let staged = stage(&output).await.expect("stages");
        std::fs::write(output.join("late"), "late").expect("the file arrives after the check");

        let error = publish(&output, staged, &manifest)
            .await
            .expect_err("non-empty at publish");

        assert!(matches!(error, VendorError::OutputNotEmpty { .. }), "{error:?}");
        assert_eq!(error.classify(), Some(ExitCode::UsageError));
        assert_eq!(std::fs::read(output.join("late")).expect("kept"), b"late");
        assert_eq!(std::fs::read_dir(&output).expect("dir").count(), 1);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .expect("parent")
            .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".ocx-vendor-"))
            .collect();
        assert!(leftovers.is_empty(), "staging is removed: {leftovers:?}");
    }

    /// A file at `DIR` is the same refusal.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_at_dir_at_publish_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manifest = manifest_for_publish(dir.path()).await;
        let output = dir.path().join("out");
        let staged = stage(&output).await.expect("stages");
        std::fs::write(&output, "a file").expect("a file takes the name");

        let error = publish(&output, staged, &manifest).await.expect_err("a file at DIR");

        assert!(matches!(error, VendorError::OutputNotEmpty { .. }), "{error:?}");
        assert_eq!(std::fs::read(&output).expect("kept"), b"a file");
    }

    /// An absent or empty `DIR` is published, and the empty one is replaced.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn an_absent_or_empty_dir_is_published() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manifest = manifest_for_publish(dir.path()).await;
        for name in ["absent", "empty"] {
            let output = dir.path().join(name);
            if name == "empty" {
                std::fs::create_dir(&output).expect("dir");
            }
            publish(&output, stage(&output).await.expect("stages"), &manifest)
                .await
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
            assert!(output.join(MANIFEST_FILE).is_file(), "{name}");
        }
    }

    /// A symlink at `DIR` is refused even when it points at an empty directory; an absent `DIR` is free.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlink_at_the_output_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let empty = dir.path().join("empty");
        std::fs::create_dir(&empty).expect("dir");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&empty, &link).expect("symlink");

        let error = ensure_output_is_free(&link).await.expect_err("a symlink is refused");
        assert!(matches!(error, VendorError::OutputNotEmpty { .. }), "{error:?}");
        assert_eq!(error.classify(), Some(ExitCode::UsageError));

        ensure_output_is_free(&empty)
            .await
            .expect("control: an empty directory is free");
        ensure_output_is_free(&dir.path().join("absent"))
            .await
            .expect("control: an absent path is free");
    }

    // ── Content half: launchers and sidecars over a staged tree ──────────────

    const ARTIFACT: &str = "application/vnd.sh.ocx.package.v1";

    /// `dep`: a `PATH` row and nothing else.
    fn dependency_bundle(env: serde_json::Value) -> serde_json::Value {
        serde_json::json!({"type": "bundle", "version": 1, "dependencies": [], "entrypoints": {}, "env": env})
    }

    /// `tool`: claims `tool`, depends on `dep` as `dep`, declares the entry point `run` dispatching to `tool`.
    fn tool_bundle(dependency: &Digest, args: serde_json::Value, env: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "type": "bundle", "version": 1, "binaries": ["tool"],
            "dependencies": [{"identifier": format!("{REGISTRY}/dep@{dependency}"), "visibility": "public", "name": "dep"}],
            "entrypoints": {"run": {"command": "tool", "args": args}},
            "env": env,
        })
    }

    /// A full linux/amd64 run of `tool:1.0` over the two bundles; the output directory and the root's digest.
    async fn vendored(
        dir: &Path,
        dependency: serde_json::Value,
        root: impl FnOnce(&Digest) -> serde_json::Value,
    ) -> (Result<VendorOutcome, VendorError>, PathBuf, Digest) {
        vendored_on(dir, ("linux", "amd64"), dependency, root).await
    }

    /// [`vendored`] for `(os, arch)`.
    async fn vendored_on(
        dir: &Path,
        (os, arch): (&str, &str),
        dependency: serde_json::Value,
        root: impl FnOnce(&Digest) -> serde_json::Value,
    ) -> (Result<VendorOutcome, VendorError>, PathBuf, Digest) {
        let (source, dep) = register_package_typed(FakeManifestSource::default(), dependency, ARTIFACT);
        let (source, leaf) = register_package_typed(source, root(&dep), ARTIFACT);
        let manager = manager_over(&dir.join("home"), register_index(source, "1.0", &leaf, &[(os, arch)]));
        let output = dir.join("out");
        let platform: Platform = format!("{os}/{arch}").parse().expect("platform");
        let outcome = manager
            .vendor(VendorRequest {
                output: output.clone(),
                manifest_only: false,
                ..packages_request(vec![package("tool", "1.0")], platform)
            })
            .await;
        (outcome, output, leaf)
    }

    fn standard_env() -> serde_json::Value {
        serde_json::json!([
            {"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public"},
            {"key": "TOOL_DEP", "type": "constant", "value": "${deps.dep.installPath}/lib", "visibility": "public"},
            {"key": "TOOL_HOME", "type": "constant", "value": "${installPath}", "visibility": "private"},
        ])
    }

    fn dependency_env() -> serde_json::Value {
        serde_json::json!([{"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public"}])
    }

    /// The record beside `launcher` (relative, no `.exe`), decoded and validated as the launcher reads it.
    fn record_at(output: &Path, launcher: &str) -> DirectRecord {
        let bytes = std::fs::read(output.join(format!("{launcher}.launch"))).expect("record");
        match ocx_launch::launch::LaunchRecord::decode(&bytes, false).expect("the launcher accepts the record") {
            ocx_launch::launch::LaunchRecord::Direct(record) => record,
            other => panic!("not a direct record: {other:?}"),
        }
    }

    /// Every `*.launch` file under `root`.
    fn records_under(root: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).expect("dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|extension| extension == RECORD_EXTENSION) {
                    found.push(path);
                }
            }
        }
        found
    }

    /// Hook-local and state removal is the writer's: every `l/` and `e/` record unsets exactly `unset_keys()`.
    #[tokio::test(flavor = "multi_thread")]
    async fn every_written_record_unsets_the_writers_keys() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, _) = vendored(dir.path(), dependency_bundle(dependency_env()), |dep| {
            tool_bundle(dep, serde_json::json!([]), standard_env())
        })
        .await;
        outcome.expect("the full run writes");

        let records = records_under(&output);
        let mut seen = std::collections::BTreeSet::new();
        for path in &records {
            let relative = path.strip_prefix(&output).expect("under the output");
            let launcher = relative.with_extension("");
            let record = record_at(&output, &launcher.to_string_lossy());
            assert_eq!(
                record.unset,
                [
                    "__OCX_ENV_PWD",
                    "__OCX_ENV_STATE",
                    "__OCX_ENV_STOOD_DOWN",
                    "__OCX_HANDOVER"
                ],
                "{}",
                relative.display()
            );
            assert_eq!(
                record.unset,
                crate::launcher::direct::unset_keys(),
                "{}",
                relative.display()
            );
            seen.insert(relative.components().next().map(|part| part.as_os_str().to_owned()));
        }
        // Read floor: the check saw both kinds of record, `l/tool`, `l/run` and `p/<HEX16>/e/run`.
        assert_eq!(records.len(), 3, "{records:?}");
        assert_eq!(seen.len(), 2, "{seen:?}");
    }

    /// `l/NAME` starts its own name on the selection's interface composition: packages in composition order, the
    /// author's rows with their keys, no private row, and the run's platform.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_selection_launcher_starts_its_name_in_the_selection_composition() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, leaf) = vendored(dir.path(), dependency_bundle(dependency_env()), |dep| {
            tool_bundle(dep, serde_json::json!([]), standard_env())
        })
        .await;
        outcome.expect("the full run writes");

        let record = record_at(&output, "l/tool");
        assert_eq!(record.self_path, "l/tool");
        assert_eq!(record.command, "tool");
        assert!(record.args.is_empty());
        assert_eq!(record.platform["os"], "linux");
        assert_eq!(record.platform["architecture"], "amd64");
        let identifiers: Vec<&str> = record.packages.iter().map(|row| row.identifier.as_str()).collect();
        assert_eq!(identifiers.len(), 2, "{identifiers:?}");
        assert!(
            identifiers[1].ends_with(&leaf.to_string()),
            "the root composes last: {identifiers:?}"
        );
        let root = &record.packages[1];
        assert_eq!(
            root.content_dir,
            VendorLayout::relative_content_dir(&package_key(&leaf))
        );
        assert_eq!(root.dependencies.len(), 1);
        assert_eq!(root.dependencies[0].identifier, identifiers[0]);
        assert_eq!(root.dependencies[0].visibility, "public");
        assert_eq!(root.dependencies[0].name, "dep");
        let rows: Vec<(&str, &str, &str)> = record
            .env
            .iter()
            .map(|row| {
                (
                    row.key.as_str(),
                    row.package.as_deref().expect("package"),
                    row.value.as_deref().expect("value"),
                )
            })
            .collect();
        assert!(
            rows.contains(&("PATH", identifiers[0], "${installPath}/bin")),
            "{rows:?}"
        );
        assert!(
            rows.contains(&("TOOL_DEP", identifiers[1], "${deps.dep.installPath}/lib")),
            "{rows:?}"
        );
        assert!(
            !rows.iter().any(|(key, ..)| *key == "TOOL_HOME"),
            "a private row: {rows:?}"
        );
    }

    /// `tool` with `dep` behind a private edge: the interface composition does not admit it.
    fn tool_with_private_dependency(dependency: &Digest, env: serde_json::Value) -> serde_json::Value {
        let mut bundle = tool_bundle(dependency, serde_json::json!([]), env);
        bundle["dependencies"][0]["visibility"] = serde_json::json!("private");
        bundle
    }

    /// A dependency a written value names through `${deps.NAME.installPath}` is listed after the composed packages
    /// even when the composition did not admit it, and it carries no `env` rows.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_named_dependency_the_composition_did_not_admit_is_listed_without_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, leaf) = vendored(dir.path(), dependency_bundle(dependency_env()), |dep| {
            tool_with_private_dependency(dep, standard_env())
        })
        .await;
        outcome.expect("the full run writes");

        let record = record_at(&output, "l/tool");
        let identifiers: Vec<&str> = record.packages.iter().map(|row| row.identifier.as_str()).collect();
        assert_eq!(identifiers.len(), 2, "{identifiers:?}");
        assert!(
            identifiers[0].ends_with(&leaf.to_string()),
            "composed first: {identifiers:?}"
        );
        assert!(
            record
                .env
                .iter()
                .all(|row| row.package.as_deref() == Some(identifiers[0])),
            "the listed dependency carries no rows: {:?}",
            record.env
        );
        assert!(record.packages[1].entrypoints_dir.is_none());
    }

    /// A dependency no written value names is not listed: it is not in the composition and nothing renders its path.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unnamed_dependency_the_composition_did_not_admit_is_not_listed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, _) = vendored(dir.path(), dependency_bundle(dependency_env()), |dep| {
            tool_with_private_dependency(dep, dependency_env())
        })
        .await;
        outcome.expect("the full run writes");

        let record = record_at(&output, "l/tool");
        assert_eq!(record.packages.len(), 1, "{:?}", record.packages);
    }

    /// `p/<HEX16>/e/NAME` starts the dispatch command with the baked arguments, on its package's private
    /// composition, as `ocx launcher exec` composes it.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_entrypoint_launcher_starts_its_dispatch_command_in_its_packages_composition() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, leaf) = vendored(dir.path(), dependency_bundle(dependency_env()), |dep| {
            tool_bundle(dep, serde_json::json!(["--fast", "$${literal}"]), standard_env())
        })
        .await;
        outcome.expect("the full run writes");

        let launcher = VendorLayout::relative_entrypoint_launcher(&package_key(&leaf), "run", false);
        let record = record_at(&output, &launcher);
        assert_eq!(record.self_path, launcher);
        assert_eq!(record.command, "tool");
        assert_eq!(record.args, ["--fast", "$${literal}"], "an escape stays an escape");
        assert!(
            record.env.iter().any(|row| row.key == "TOOL_HOME"),
            "the private row: {:?}",
            record.env
        );
        assert!(output.join(&launcher).is_file());
    }

    /// One `list` key with two separators is refused as `ocx exec` refuses it; one separator is written.
    #[tokio::test(flavor = "multi_thread")]
    async fn list_separators_are_reconciled_before_a_record_is_written() {
        let list = |separator: &str| {
            serde_json::json!([{
                "key": "FLAGS", "type": "list", "separator": separator, "value": "x", "visibility": "public",
            }])
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, _) = vendored(dir.path(), dependency_bundle(list(":")), |dep| {
            tool_bundle(dep, serde_json::json!([]), list(","))
        })
        .await;
        let error = outcome.expect_err("two separators for one key");
        assert!(
            matches!(error, VendorError::ListSeparator(ListSeparatorError::Conflict { .. })),
            "{error:?}"
        );
        assert_eq!(error.classify(), Some(ExitCode::DataError));
        assert!(!output.exists(), "nothing is published");

        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, _) = vendored(dir.path(), dependency_bundle(list(":")), |dep| {
            tool_bundle(dep, serde_json::json!([]), list(":"))
        })
        .await;
        outcome.expect("control: one separator");
        let separators: Vec<_> = record_at(&output, "l/tool")
            .env
            .into_iter()
            .map(|row| row.separator)
            .collect();
        assert_eq!(separators, [Some(":".to_owned()), Some(":".to_owned())]);
    }

    /// A dependency composes before the declaring package, and an entry-point argument's key still renders against
    /// the declaring package: the one whose entry-point directory holds the launcher.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_install_path_argument_behind_a_dependency_names_the_declaring_package() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (outcome, output, leaf) = vendored(dir.path(), dependency_bundle(dependency_env()), |dep| {
            tool_bundle(dep, serde_json::json!(["${installPath}/conf"]), standard_env())
        })
        .await;
        outcome.expect("the record names its declaring package by location");
        let launcher = VendorLayout::relative_entrypoint_launcher(&package_key(&leaf), "run", false);
        let record = record_at(&output, &launcher);
        assert_eq!(record.args, ["${installPath}/conf"]);
        assert!(
            record.packages.len() > 1,
            "a dependency composes too: {:?}",
            record.packages
        );
        assert_ne!(
            record.packages.first().map(|package| &package.identifier),
            record.declaring_package(false).map(|package| &package.identifier),
            "the dependency composes first, so position would name the wrong package"
        );
        let declaring = record
            .declaring_package(false)
            .expect("the launcher's directory names a package");
        assert_eq!(
            declaring.entrypoints_dir.as_deref(),
            launcher.rsplit_once('/').map(|(directory, _)| directory)
        );
    }

    #[test]
    fn windows_and_macos_targets_fold_case_and_linux_does_not() {
        let platform = |text: &str| text.parse::<Platform>().expect("platform");
        assert!(folds_case(&platform("windows/amd64")));
        assert!(folds_case(&platform("darwin/arm64")));
        assert!(!folds_case(&platform("linux/amd64")));
    }

    // ── A vendor run writes nothing into the index directory ─────────────────

    /// Every file under `root` with its bytes; an absent `root` is empty.
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    let bytes = std::fs::read(&path).expect("file");
                    files.insert(path, bytes);
                }
            }
        }
        files
    }

    /// Placing a digest-addressed package over a seeded, writable index leaves the index directory as it was:
    /// resolving an image index through a writable chain persists a dispatch object, so this fails
    /// when `place_package` resolves with the manager it was given.
    #[tokio::test(flavor = "multi_thread")]
    async fn placing_a_package_writes_nothing_into_the_index_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let home = dir.path().join("home");
        let (source, leaf) = register_leaf(FakeManifestSource::default(), serde_json::json!([]));
        let document = index_document(&leaf, &[("linux", "amd64")]);
        let index_digest = Algorithm::Sha256.hash(document.as_bytes());
        let source = source
            .with("1.0", document.as_bytes())
            .with(&index_digest.to_string(), document.as_bytes());
        let manager = manager_over(&home, source);
        let store = ocx_index::IndexStore::machine_local(&FileStructure::with_root(home));
        std::fs::create_dir_all(store.root()).expect("index directory");
        std::fs::write(store.root().join("seed.json"), b"{}").expect("seed");
        let before = snapshot(store.root());
        let layout = VendorLayout::new(dir.path().join("out"));

        // The leaf carries no artifact type, so the pull ends in an error; the resolve it follows has run.
        let result = place_package(
            &manager,
            &linux_amd64(),
            &layout,
            SetupGroups::new(),
            &closure_node(&index_digest).identifier,
            false,
            &package_key(&index_digest),
            packages_request(Vec::new(), linux_amd64()).link_modes,
            true,
        )
        .await;

        assert!(result.is_err(), "the pull fails: {result:?}");
        let after = snapshot(store.root());
        assert_eq!(
            after.keys().collect::<Vec<_>>(),
            before.keys().collect::<Vec<_>>(),
            "no file was added to the index directory"
        );
        assert_eq!(after, before, "the index directory is byte-identical");
    }

    /// A full run lists one `vendor.packages` row per closure package, in digest order, at its `p/<HEX16>` paths;
    /// a package without entry points has no `entrypoints_dir`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_full_run_lists_every_package_of_the_closure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let artifact = "application/vnd.sh.ocx.package.v1";
        let (source, dependency) = register_package_typed(
            FakeManifestSource::default(),
            serde_json::json!({"type": "bundle", "version": 1, "dependencies": [], "entrypoints": {}, "env": []}),
            artifact,
        );
        let (source, root) = register_package_typed(
            source,
            serde_json::json!({
                "type": "bundle", "version": 1, "entrypoints": {}, "env": [],
                "dependencies": [{"identifier": format!("{REGISTRY}/dep@{dependency}"), "visibility": "public", "name": "dep"}],
            }),
            artifact,
        );
        let manager = manager_over(
            &dir.path().join("home"),
            register_index(source, "1.0", &root, &[("linux", "amd64")]),
        );
        let output = dir.path().join("out");
        let outcome = manager
            .vendor(VendorRequest {
                output: output.clone(),
                manifest_only: false,
                ..packages_request(vec![package("tool", "1.0")], linux_amd64())
            })
            .await
            .expect("the full run writes");

        assert_eq!(outcome.content, VendorContent::Present);
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&outcome.manifest_path).expect("manifest")).expect("json");
        let mut digests = [dependency, root];
        digests.sort_by_key(ToString::to_string);
        let rows = written["vendor"]["packages"].as_array().expect("package rows");
        assert_eq!(rows.len(), 2, "{written}");
        for (row, digest) in rows.iter().zip(&digests) {
            let key = package_key(digest);
            assert_eq!(row["digest"], digest.to_string(), "{row}");
            let identifier = row["identifier"].as_str().expect("identifier");
            assert!(!identifier.contains('@'), "{row}");
            assert_eq!(row["pinned_identifier"], format!("{identifier}@{digest}"), "{row}");
            assert_eq!(row["package_dir"], VendorLayout::relative_package_dir(&key));
            assert_eq!(row["content_dir"], VendorLayout::relative_content_dir(&key));
            assert!(row.get("entrypoints_dir").is_none(), "{row}");
            assert_eq!(row["symlinks"], serde_json::json!([]));
            assert!(output.join(VendorLayout::relative_content_dir(&key)).is_dir(), "{row}");
        }
        assert_eq!(written["vendor"]["launchers"], serde_json::json!([]));
        assert_eq!(
            written["vendor"]["link_modes"],
            serde_json::json!({"symlink": "keep", "hardlink": "keep"})
        );
    }

    /// An index that tells the writable instance from its read-only view: any read of the writable one is a
    /// write path a vendor run must not take; the view counts the reads it served.
    #[derive(Clone)]
    struct ViewProbe {
        view: bool,
        writable_reads: Arc<std::sync::atomic::AtomicUsize>,
        view_reads: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl ViewProbe {
        fn touch(&self) {
            let counter = if self.view {
                &self.view_reads
            } else {
                &self.writable_reads
            };
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[async_trait::async_trait]
    impl ocx_index::IndexImpl for ViewProbe {
        async fn list_repositories(&self, _: &str) -> ocx_index::error::Result<Vec<String>> {
            Ok(Vec::new())
        }
        async fn list_tags(&self, _: &PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
            Ok(None)
        }
        async fn fetch_manifest(
            &self,
            _: &PackageRef,
            _: ocx_index::IndexOperation,
        ) -> ocx_index::error::Result<Option<(Digest, ocx_oci::Manifest)>> {
            Ok(None)
        }
        async fn fetch_manifest_digest(
            &self,
            _: &PackageRef,
            _: ocx_index::IndexOperation,
        ) -> ocx_index::error::Result<Option<Digest>> {
            Ok(None)
        }
        async fn fetch_blob(&self, _: &PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
            Ok(None)
        }
        async fn declared_publishers(&self, _: &PackageRef) -> ocx_index::error::Result<ocx_index::DeclaredPublishers> {
            self.touch();
            Ok(ocx_index::DeclaredPublishers::Undeclared)
        }
        async fn committed_publishers(
            &self,
            _: &PackageRef,
        ) -> ocx_index::error::Result<ocx_index::DeclaredPublishers> {
            self.touch();
            Ok(ocx_index::DeclaredPublishers::Undeclared)
        }
        fn box_clone(&self) -> Box<dyn ocx_index::IndexImpl> {
            Box::new(self.clone())
        }
        fn read_only_view(&self) -> Box<dyn ocx_index::IndexImpl> {
            Box::new(Self {
                view: true,
                ..self.clone()
            })
        }
    }

    /// The trust checks of a vendor run ask the index through its read-only view only: with a covering
    /// `signatures = "required"` registry the check reads the index, and every read lands on the view.
    /// Fails when `verify_selection` uses the manager it was given.
    #[tokio::test(flavor = "multi_thread")]
    async fn verifying_a_selection_reads_the_index_only_through_the_read_only_view() {
        use std::sync::atomic::Ordering::SeqCst;

        let dir = tempfile::tempdir().expect("tempdir");
        let probe = ViewProbe {
            view: false,
            writable_reads: Arc::default(),
            view_reads: Arc::default(),
        };
        let config: ocx_config::Config =
            toml::from_str(&format!("[registries.\"{REGISTRY}\"]\nsignatures = \"required\"\n")).expect("config");
        let auto_verify = super::super::auto_verify::AutoVerify::new(super::super::auto_verify::AutoVerifyInput {
            operator_policies: Vec::new(),
            project_policies: Vec::new(),
            config,
            registry_client: ocx_oci::Client::with_transport(Box::new(
                ocx_oci::client::test_transport::StubTransport::new(
                    ocx_oci::client::test_transport::StubTransportData::new(),
                ),
            )),
            rekor_url: "http://127.0.0.1:3000".parse().expect("url"),
            offline: true,
            state: ocx_store::file_structure::StateStore::new(dir.path().join("state")),
            sigstore_trust: None,
            home_trusted_root: None,
            user_opted_out: false,
        });
        let manager = PackageManager::new(
            FileStructure::with_root(dir.path().join("home")),
            Index::from_impl(probe.clone()),
            None,
            REGISTRY,
        )
        .with_auto_verify(Some(auto_verify));
        let digest = Algorithm::Sha256.hash(b"leaf");
        let node = closure_node(&digest);
        let closures = ClosureSet {
            roots: vec![SelectedRoot {
                requested: node.identifier.as_identifier().clone(),
                pinned: node.identifier.clone(),
                nodes: 0..1,
            }],
            surface: vec![node],
        };

        // The registry requires signatures and declares no publisher, so the check refuses; the read it made is the subject.
        let _ = verify_selection(&manager, &closures).await;

        assert!(probe.view_reads.load(SeqCst) > 0, "the check read the index (control)");
        assert_eq!(
            probe.writable_reads.load(SeqCst),
            0,
            "no read went to the writable index"
        );
    }

    // ── Patched runs: companions placed, listed and baked ────────────────────

    const PATCH_REGISTRY: &str = "patches.example.com";

    /// How the companion of a [`PatchWorld`] overlaps the base closure.
    #[derive(Clone, Copy, PartialEq)]
    enum Overlap {
        /// The companion `cmp` and its dependency `dep` are packages of their own.
        None,
        /// The companion is the base package `a`, matched to `b`.
        CompanionIsBase,
        /// As [`Overlap::CompanionIsBase`], with `b` depending on `a`: the companion is in `b`'s own closure.
        CompanionIsBaseDependency,
        /// The companion `cmp` depends on the base package `a`.
        DependencyIsBase,
        /// As [`Overlap::None`], with an entry point on base `a` (`run`) and on the companion's dependency
        /// (`depcmd`), and a companion variable `PATCH_PRIVATE` only a private surface carries.
        EntryPoints,
    }

    /// A patch world on `manager_over`: two bases `a:1.0` and `b:2.0`, one companion every base matches
    /// (`PATCH_COMPANION=present`), installed in the store.
    struct PatchWorld {
        manager: PackageManager,
        companion: Digest,
        dependency: Digest,
        bases: [Digest; 2],
    }

    impl PatchWorld {
        /// The companion's rule is seeded and the companion installed, unless `installed` is false.
        async fn new(dir: &Path, installed: bool) -> Self {
            Self::build(dir, installed, Overlap::None).await
        }

        async fn build(dir: &Path, installed: bool, overlap: Overlap) -> Self {
            Self::build_declaring(dir, installed, overlap, ("", ""), None).await
        }

        /// A world whose manager reaches a registry that records its calls in `data`.
        async fn online(dir: &Path, data: &ocx_oci::client::test_transport::StubTransportData) -> Self {
            Self::build_declaring(dir, true, Overlap::None, ("", ""), Some(data)).await
        }

        /// A world whose index declares publishers for the one repository `declares` names.
        async fn build_declaring(
            dir: &Path,
            installed: bool,
            overlap: Overlap,
            declares: (&'static str, &'static str),
            registry: Option<&ocx_oci::client::test_transport::StubTransportData>,
        ) -> Self {
            use super::super::patch_discovery::{PatchTagMap, patch_descriptor_id};
            use super::super::resolve::phase4_spec_tests::{
                seed_companion_pin, seed_global_descriptor_rules, seed_package_with_metadata,
            };
            use ocx_package::metadata::visibility::Visibility;
            use ocx_package::resolved_package::{ResolvedDependency, ResolvedPackage};

            let base_bundle = |name: &str| {
                let entrypoints = if overlap == Overlap::EntryPoints && name == "a" {
                    serde_json::json!({"run": {"command": "a"}})
                } else {
                    serde_json::json!({})
                };
                serde_json::json!({
                    "type": "bundle", "version": 1, "binaries": [name], "dependencies": [], "entrypoints": entrypoints,
                    "env": [{"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public"}],
                })
            };
            let (source, base_a) = register_package_typed(FakeManifestSource::default(), base_bundle("a"), ARTIFACT);
            let mut base_b_bundle = base_bundle("b");
            if overlap == Overlap::CompanionIsBaseDependency {
                base_b_bundle["dependencies"] = serde_json::json!([{
                    "identifier": format!("{REGISTRY}/a@{base_a}"), "visibility": "public", "name": "a"
                }]);
            }
            let (source, base_b) = register_package_typed(source, base_b_bundle, ARTIFACT);
            let dependency_entrypoints = if overlap == Overlap::EntryPoints {
                serde_json::json!({"depcmd": {"command": "depcmd"}})
            } else {
                serde_json::json!({})
            };
            let dependency_metadata = serde_json::json!({
                "type": "bundle", "version": 1, "dependencies": [], "entrypoints": dependency_entrypoints,
                "env": [{"key": "PATCH_DEP", "type": "constant", "value": "${installPath}/dep", "visibility": "public"}],
            });
            let (source, dependency) = match overlap {
                Overlap::DependencyIsBase => (source, base_a.clone()),
                _ => register_package_typed(source, dependency_metadata.clone(), ARTIFACT),
            };
            let (dependency_repository, dependency_metadata) = match overlap {
                Overlap::DependencyIsBase => ("a", base_bundle("a")),
                _ => ("dep", dependency_metadata),
            };
            let dependency_registry = if overlap == Overlap::DependencyIsBase {
                REGISTRY
            } else {
                PATCH_REGISTRY
            };
            let mut companion_env = vec![
                serde_json::json!({"key": "PATCH_COMPANION", "type": "constant", "value": "${deps.dep.installPath}", "visibility": "interface"}),
            ];
            if overlap == Overlap::EntryPoints {
                companion_env.push(
                    serde_json::json!({"key": "PATCH_PRIVATE", "type": "constant", "value": "private", "visibility": "private"}),
                );
            }
            let companion_metadata = serde_json::json!({
                "type": "bundle", "version": 1, "entrypoints": {},
                "dependencies": [{"identifier": format!("{dependency_registry}/{dependency_repository}@{dependency}"), "visibility": "public", "name": "dep"}],
                "env": companion_env,
            });
            let (source, companion) = match overlap {
                Overlap::CompanionIsBase | Overlap::CompanionIsBaseDependency => (source, base_a.clone()),
                _ => register_package_typed(source, companion_metadata.clone(), ARTIFACT),
            };
            let source = register_index(source, "1.0", &base_a, &[("linux", "amd64")]);
            let source = register_index(source, "2.0", &base_b, &[("linux", "amd64")]);

            let home = dir.join("home");
            let config = crate::test_support::patch_config(PATCH_REGISTRY, false);
            let manager = manager_with_client(
                &home,
                DeclaringSource { source, declares },
                registry.map(ocx_oci::client::test_transport::stub_client),
            )
            .with_patches(Some(config.clone()));
            let tag = match overlap {
                Overlap::CompanionIsBase | Overlap::CompanionIsBaseDependency => {
                    PackageRef::new_registry("a", REGISTRY).clone_with_tag("1.0")
                }
                _ => PackageRef::new_registry("cmp", PATCH_REGISTRY).clone_with_tag("latest"),
            };
            if installed {
                let dependency_id = PinnedPackageRef::try_from(
                    PackageRef::new_registry(dependency_repository, dependency_registry)
                        .clone_with_digest(dependency.clone()),
                )
                .expect("pinned");
                let companion_id =
                    PinnedPackageRef::try_from(tag.clone_with_digest(companion.clone())).expect("pinned");
                let store = &manager.file_structure().packages;
                seed_package_with_metadata(store, &dependency_id, &ResolvedPackage::new(), &dependency_metadata);
                if matches!(overlap, Overlap::CompanionIsBase | Overlap::CompanionIsBaseDependency) {
                    seed_package_with_metadata(store, &companion_id, &ResolvedPackage::new(), &base_bundle("a"));
                } else {
                    let closure = ResolvedPackage {
                        dependencies: vec![ResolvedDependency {
                            identifier: dependency_id,
                            visibility: Visibility::PUBLIC,
                        }],
                    };
                    seed_package_with_metadata(store, &companion_id, &closure, &companion_metadata);
                }
                seed_companion_pin(manager.file_structure(), &tag, &companion);
            }
            let rule = match overlap {
                Overlap::CompanionIsBase | Overlap::CompanionIsBaseDependency => format!("{REGISTRY}/b"),
                _ => "*".to_owned(),
            };
            seed_global_descriptor_rules(
                &manager,
                &config,
                serde_json::json!([{"match": rule, "packages": [tag.to_string()]}]),
            )
            .await;
            // Offline, a vendor run needs an earlier lookup's answer for each root's own descriptor too.
            for repository in ["a", "b"] {
                let path = manager
                    .file_structure()
                    .patch_descriptor_path(&patch_descriptor_id(&config, &package(repository, "1.0")));
                let stamp = path.with_file_name("patch-state.stamp");
                PatchTagMap::write_no_descriptor(&path, &stamp).await.expect("record");
            }
            Self {
                manager,
                companion,
                dependency,
                bases: [base_a, base_b],
            }
        }

        fn request(&self, output: &Path, patches: VendorPatches) -> VendorRequest {
            VendorRequest {
                output: output.to_path_buf(),
                manifest_only: false,
                patches,
                ..packages_request(vec![package("a", "1.0"), package("b", "2.0")], linux_amd64())
            }
        }

        async fn vendor(&self, output: &Path, patches: VendorPatches) -> Result<VendorOutcome, VendorError> {
            self.manager.vendor(self.request(output, patches)).await
        }
    }

    fn baked() -> VendorPatches {
        VendorPatches::Baked {
            no_patches: BTreeSet::new(),
        }
    }

    fn manifest_json(output: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(output.join(MANIFEST_FILE)).expect("manifest")).expect("json")
    }

    fn row_of<'a>(manifest: &'a serde_json::Value, digest: &Digest) -> Option<&'a serde_json::Value> {
        manifest["vendor"]["packages"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["digest"] == digest.to_string())
    }

    /// The `e/` record of a package whose private surface matches a companion carries the companion's private rows,
    /// as `ocx launcher exec` composes them; the interface launchers of `l/` do not.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_entrypoint_record_carries_the_private_overlay_its_installed_entry_point_gets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::build(dir.path(), true, Overlap::EntryPoints).await;
        let output = dir.path().join("out");
        world.vendor(&output, baked()).await.expect("the patched run writes");

        let launcher = VendorLayout::relative_entrypoint_launcher(&package_key(&world.bases[0]), "run", false);
        let record = record_at(&output, &launcher);
        let keys: Vec<&str> = record.env.iter().map(|row| row.key.as_str()).collect();
        assert!(keys.contains(&"PATCH_PRIVATE"), "{keys:?}");
        assert!(
            !keys.contains(&"PATCH_COMPANION"),
            "an interface row is not on the private surface: {keys:?}"
        );
        let identifiers: Vec<&str> = record.packages.iter().map(|row| row.identifier.as_str()).collect();
        let private = record.env.iter().find(|row| row.key == "PATCH_PRIVATE").expect("row");
        assert!(
            private
                .package
                .as_deref()
                .is_some_and(|package| identifiers.contains(&package)),
            "the row names a listed package: {private:?} in {identifiers:?}"
        );
        let interface = record_at(&output, "l/a");
        assert!(
            interface.env.iter().all(|row| row.key != "PATCH_PRIVATE"),
            "the interface launcher stays off the private surface"
        );
    }

    /// A package of a companion's closure whose entry points `ocx exec` puts on `PATH` has an `e/` directory with its
    /// launchers, and the launchers of `l/` name it; the companion itself has none.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_dependency_with_entry_points_is_reachable_through_the_launchers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::build(dir.path(), true, Overlap::EntryPoints).await;
        let output = dir.path().join("out");
        world.vendor(&output, baked()).await.expect("the patched run writes");

        let manifest = manifest_json(&output);
        let dependency = row_of(&manifest, &world.dependency).expect("row");
        let entrypoints_dir = dependency["entrypoints_dir"].as_str().expect("an e/ directory");
        assert!(output.join(entrypoints_dir).join("depcmd").is_file());
        assert!(
            row_of(&manifest, &world.companion)
                .expect("row")
                .get("entrypoints_dir")
                .is_none()
        );

        for name in ["a", "b"] {
            let record = record_at(&output, &format!("l/{name}"));
            let row = record
                .packages
                .iter()
                .find(|row| row.entrypoints_dir.as_deref() == Some(entrypoints_dir))
                .expect("the dependency is listed with its e/ directory");
            assert!(
                record
                    .entrypoints
                    .iter()
                    .any(|entry| entry.name == "depcmd" && entry.package.as_deref() == Some(row.identifier.as_str())),
                "{name}: {:?}",
                record.entrypoints
            );
        }
        let launchers: Vec<_> = manifest["vendor"]["launchers"]
            .as_array()
            .expect("launchers")
            .iter()
            .map(|launcher| launcher["name"].as_str().expect("name"))
            .collect();
        assert!(
            !launchers.contains(&"depcmd"),
            "the launcher set stays the unpatched run's: {launchers:?}"
        );
    }

    /// A companion both bases matched is placed once under its own key, with one row; its dependency, which the
    /// base closure lacks, has a key, a placement and a row of its own; neither has an `e/` directory.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_for_two_packages_and_its_new_dependency_are_placed_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), true).await;
        let output = dir.path().join("out");

        world.vendor(&output, baked()).await.expect("the patched run writes");

        let manifest = manifest_json(&output);
        assert_eq!(
            manifest["vendor"]["packages"].as_array().expect("rows").len(),
            4,
            "{manifest}"
        );
        for digest in [&world.companion, &world.dependency] {
            let row = row_of(&manifest, digest).expect("a row for the package a companion brings");
            assert!(row.get("entrypoints_dir").is_none(), "{row}");
            let package_dir = output.join(row["package_dir"].as_str().expect("package_dir"));
            let names: Vec<_> = std::fs::read_dir(&package_dir)
                .expect("placed")
                .map(|entry| entry.expect("entry").file_name())
                .collect();
            assert_eq!(names, ["c"], "no entry-point directory under {}", package_dir.display());
        }
        assert_eq!(
            std::fs::read_dir(output.join("p")).expect("p").count(),
            4,
            "two bases, the companion and its dependency, each once"
        );
    }

    /// Each launcher's record lists the companion and its dependency after the base packages, without an
    /// `entrypoints_dir`, and the overlay row follows the base rows and names the companion's row.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_launcher_record_lists_the_companion_rows_and_the_overlay_after_the_base() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), true).await;
        let output = dir.path().join("out");
        world.vendor(&output, baked()).await.expect("the patched run writes");
        let manifest = manifest_json(&output);
        let identifier_of = |digest: &Digest| {
            row_of(&manifest, digest).expect("row")["pinned_identifier"]
                .as_str()
                .expect("pinned")
                .to_owned()
        };

        for name in ["a", "b"] {
            let record = record_at(&output, &format!("l/{name}"));
            let listed: Vec<&str> = record.packages.iter().map(|row| row.identifier.as_str()).collect();
            let companion = identifier_of(&world.companion);
            let dependency = identifier_of(&world.dependency);
            assert!(
                listed.iter().position(|id| *id == dependency) < listed.iter().position(|id| *id == companion),
                "the dependency is listed before the companion: {listed:?}"
            );
            for row in record
                .packages
                .iter()
                .filter(|row| row.identifier == companion || row.identifier == dependency)
            {
                assert!(row.entrypoints_dir.is_none(), "{row:?}");
            }
            assert_eq!(listed.iter().filter(|id| **id == companion).count(), 1, "{listed:?}");
            let companion_row = record
                .packages
                .iter()
                .find(|row| row.identifier == companion)
                .expect("row");
            assert_eq!(
                companion_row
                    .dependencies
                    .iter()
                    .map(|edge| edge.identifier.as_str())
                    .collect::<Vec<_>>(),
                [dependency.as_str()]
            );
            let overlay = record
                .env
                .iter()
                .position(|row| row.key == "PATCH_COMPANION")
                .expect("overlay row");
            let base_rows = record.env.iter().rposition(|row| row.key == "PATH").expect("base row");
            assert!(
                base_rows < overlay,
                "the overlay follows the base rows: {:?}",
                record.env
            );
            assert_eq!(record.env[overlay].package.as_deref(), Some(companion.as_str()));
            assert!(
                record
                    .env
                    .iter()
                    .any(|row| row.key == "PATCH_DEP" && row.package.as_deref() == Some(dependency.as_str())),
                "the companion's dependency declares its own row: {:?}",
                record.env
            );
        }
    }

    /// The launchers and the entry points of a patched run equal the unpatched run's.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_patched_run_writes_the_launchers_of_an_unpatched_run() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), true).await;
        let (plain, patched) = (dir.path().join("plain"), dir.path().join("patched"));
        world
            .vendor(&plain, VendorPatches::Off)
            .await
            .expect("the plain run writes");
        world.vendor(&patched, baked()).await.expect("the patched run writes");

        let names = |output: &Path| -> BTreeSet<String> {
            std::fs::read_dir(output.join("l"))
                .expect("l")
                .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(&patched), names(&plain));
        assert!(!names(&plain).is_empty(), "control: the run wrote launchers");
        assert_eq!(
            manifest_json(&patched)["vendor"]["launchers"],
            manifest_json(&plain)["vendor"]["launchers"]
        );
        let entry_points = |output: &Path| records_under(output).len();
        assert_eq!(entry_points(&patched), entry_points(&plain));
    }

    /// `--manifest-only` resolves no patch set, whatever the switch says; a content run resolves one.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_manifest_only_request_with_baked_patches_resolves_no_patch_set() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), true).await;
        let output = dir.path().join("out");

        let content = select(&world.manager, &world.request(&output, baked()))
            .await
            .expect("selects");
        let manifest_only = select(
            &world.manager,
            &VendorRequest {
                manifest_only: true,
                ..world.request(&output, baked())
            },
        )
        .await
        .expect("selects");

        assert_eq!(content.patches.as_ref().map(|set| set.companions().len()), Some(1));
        assert!(manifest_only.patches.is_none());
        assert_eq!(
            manifest_only.keys,
            package_keys_of(&manifest_only.closures.surface, None).expect("keys")
        );
    }

    /// A companion, or a package of its closure, that the base closure already holds keeps its base position, is
    /// listed once, and every launcher record of the run decodes and validates as the launcher reads it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_package_the_base_already_holds_is_listed_once_in_a_valid_record() {
        for overlap in [
            Overlap::CompanionIsBase,
            Overlap::CompanionIsBaseDependency,
            Overlap::DependencyIsBase,
        ] {
            let dir = tempfile::tempdir().expect("tempdir");
            let world = PatchWorld::build(dir.path(), true, overlap).await;
            let output = dir.path().join("out");
            world.vendor(&output, baked()).await.expect("the patched run writes");
            let manifest = manifest_json(&output);
            let shared = &world.bases[0];

            let rows = manifest["vendor"]["packages"].as_array().expect("rows");
            let held = rows
                .iter()
                .filter(|row| row["digest"].as_str() == Some(shared.to_string().as_str()))
                .count();
            assert_eq!(held, 1, "the shared package has one row");
            let shared_row = row_of(&manifest, shared).expect("row");
            let pinned = shared_row["pinned_identifier"].as_str().expect("pinned");
            for name in ["a", "b"] {
                let record = record_at(&output, &format!("l/{name}"));
                let listed = record.packages.iter().filter(|row| row.identifier == pinned).count();
                assert_eq!(listed, 1, "{name}: listed once");
                assert!(
                    record.packages.iter().position(|row| row.identifier == pinned) < Some(2),
                    "{name}: it keeps its base position"
                );
            }
            // The companion reaches `b` only when it is the base package `a`; its overlay follows `b`'s base rows.
            if overlap == Overlap::CompanionIsBase {
                let record = record_at(&output, "l/b");
                assert!(
                    record.env.iter().filter(|row| row.key == "PATH").count() >= 2,
                    "b carries its own PATH row and the companion's: {:?}",
                    record.env
                );
            }
        }
    }

    /// A companion found in the store is checked under the current trust policy like a base package, as the request
    /// its rule names: a publisher its registry declares for that tag refuses it before the tree is published, where
    /// the pinned round placement runs would let it through.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_the_trust_policy_refuses_fails_the_run_and_leaves_the_target_untouched() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::build_declaring(dir.path(), true, Overlap::None, (PATCH_REGISTRY, "cmp"), None).await;
        let verifying = world
            .manager
            .clone()
            .with_auto_verify(Some(verifier_for(dir.path(), PATCH_REGISTRY, "")));
        let output = dir.path().join("out");

        verifying
            .vendor(world.request(&dir.path().join("plain"), VendorPatches::Off))
            .await
            .expect("control: the bases pass the policy");
        let error = verifying
            .vendor(world.request(&output, baked()))
            .await
            .expect_err("the companion's registry declares a publisher for it and it carries no signature");

        let VendorError::Package(crate::Error::ResolveFailed(failures)) = &error else {
            panic!("expected a resolve failure, got {error:?}");
        };
        assert_eq!(failures[0].identifier.repository(), "cmp", "{error:?}");
        assert!(!output.exists(), "an absent target stays absent");
    }

    /// Every file under `root`, relative, with its size.
    fn home_listing(root: &Path) -> BTreeMap<PathBuf, u64> {
        let mut found = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).expect("dir") {
                let entry = entry.expect("entry");
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    let size = entry.metadata().expect("metadata").len();
                    found.insert(path.strip_prefix(root).expect("under root").to_path_buf(), size);
                }
            }
        }
        found
    }

    /// A matched package with no placed row is a broken invariant of the run, never a quiet gap in the manifest.
    #[test]
    fn a_matched_package_with_no_placed_row_is_an_error() {
        let base = PinnedPackageRef::try_from(
            PackageRef::new_registry("a", REGISTRY).clone_with_digest(Algorithm::Sha256.hash(b"a")),
        )
        .expect("pinned");
        let set = VendorPatchSet {
            bases: vec![(base, Vec::new())],
            ..VendorPatchSet::default()
        };

        let error = record_applied_patches(&mut [], [&set]).expect_err("no row to list the patches on");

        assert!(
            matches!(error, VendorError::Package(crate::Error::InternalPathInvalid(_))),
            "an internal fault, not a path rule: {error:?}"
        );
        record_applied_patches(&mut [], [&VendorPatchSet::default()]).expect("control: nothing matched");
    }

    /// How many times a run reached the registry that serves the patch descriptors.
    fn patch_registry_contacts(data: &ocx_oci::client::test_transport::StubTransportData) -> usize {
        data.read()
            .auth_calls
            .iter()
            .filter(|(registry, _)| registry == PATCH_REGISTRY)
            .count()
    }

    /// With the switch off, a vendor run never asks the patch registry for a descriptor; the same world with the
    /// switch on does, so the count is a witness that discovery runs when it should.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_with_the_switch_off_never_asks_the_patch_registry_for_a_descriptor() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let world = PatchWorld::online(dir.path(), &data).await;

        world
            .vendor(&dir.path().join("off"), VendorPatches::Off)
            .await
            .expect("runs");
        assert_eq!(patch_registry_contacts(&data), 0);

        world.vendor(&dir.path().join("baked"), baked()).await.expect("runs");
        assert!(
            patch_registry_contacts(&data) > 0,
            "control: discovery reaches the registry"
        );
    }

    /// `--manifest-only` never discovers patches, whatever the switch says.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_manifest_only_run_with_baked_patches_never_asks_the_patch_registry_for_a_descriptor() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let world = PatchWorld::online(dir.path(), &data).await;
        let manifest_only = |name: &str| VendorRequest {
            manifest_only: true,
            ..world.request(&dir.path().join(name), baked())
        };

        world.manager.vendor(manifest_only("manifest")).await.expect("runs");
        assert_eq!(patch_registry_contacts(&data), 0);

        world.vendor(&dir.path().join("baked"), baked()).await.expect("runs");
        assert!(
            patch_registry_contacts(&data) > 0,
            "control: discovery reaches the registry"
        );
    }

    /// Offline, discovery reads and writes nothing: the manager has no client, and a descriptor or companion
    /// can only come from the store.
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_discovery_is_a_no_op_offline() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), true).await;
        assert!(world.manager.is_offline(), "setup: the fixture manager has no client");
        let before = home_listing(&dir.path().join("home"));

        world
            .manager
            .discover_patches_all(
                &[package("a", "1.0")],
                &linux_amd64(),
                PatchDiscoveryMode::Revalidate,
                Concurrency::cores(),
            )
            .await
            .expect("discovery");

        assert_eq!(home_listing(&dir.path().join("home")), before);
    }

    /// A companion that cannot be had fails the run before the tree is published: an absent target stays absent.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_patch_set_that_fails_leaves_the_target_untouched() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), false).await;
        let absent = dir.path().join("absent");
        let empty = dir.path().join("empty");
        std::fs::create_dir(&empty).expect("empty target");

        for output in [&absent, &empty] {
            let error = world
                .vendor(output, baked())
                .await
                .expect_err("the companion is not in the store");
            assert!(error.classify().is_some(), "{error:?}");
        }

        assert!(!absent.exists());
        assert_eq!(std::fs::read_dir(&empty).expect("empty").count(), 0);
        world
            .vendor(&dir.path().join("plain"), VendorPatches::Off)
            .await
            .expect("control: the plain run writes");
    }

    /// Each package a companion was applied to lists it by identity; the companion and its dependency list nothing,
    /// and the report side of the manifest is the unpatched run's.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_manifest_lists_the_applied_companions_and_leaves_the_report_side_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), true).await;
        let (plain, patched) = (dir.path().join("plain"), dir.path().join("patched"));
        let plain_outcome = world.vendor(&plain, VendorPatches::Off).await.expect("plain run");
        let patched_outcome = world.vendor(&patched, baked()).await.expect("patched run");

        let (before, after) = (manifest_json(&plain), manifest_json(&patched));
        let companion = row_of(&after, &world.companion).expect("companion row");
        for base in [&world.bases[0], &world.bases[1]] {
            let applied = row_of(&after, base).expect("base row")["patches"]
                .as_array()
                .expect("patches")
                .clone();
            assert_eq!(applied.len(), 1, "{applied:?}");
            for field in ["identifier", "pinned_identifier", "digest"] {
                assert_eq!(applied[0][field], companion[field], "{field}");
            }
        }
        for digest in [&world.companion, &world.dependency] {
            assert!(row_of(&after, digest).expect("row").get("patches").is_none());
        }
        let without_vendor = |manifest: &serde_json::Value| {
            let mut report = manifest.clone();
            report.as_object_mut().expect("object").remove("vendor");
            report
        };
        assert_eq!(without_vendor(&after), without_vendor(&before));
        assert_eq!(patched_outcome.tool_count, plain_outcome.tool_count);
        assert_eq!(
            patched_outcome
                .packages
                .iter()
                .map(|package| &package.pinned)
                .collect::<Vec<_>>(),
            plain_outcome
                .packages
                .iter()
                .map(|package| &package.pinned)
                .collect::<Vec<_>>(),
            "the stdout report names the unpatched packages"
        );
    }

    /// A patched run in which no rule matches writes the bytes the unpatched run writes.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_opted_in_run_with_no_matching_rule_writes_the_unpatched_manifest_bytes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let world = PatchWorld::new(dir.path(), true).await;
        let config = crate::test_support::patch_config(PATCH_REGISTRY, false);
        // A descriptor whose one rule matches no package of the run.
        super::super::resolve::phase4_spec_tests::seed_global_descriptor_rules(
            &world.manager,
            &config,
            serde_json::json!([{"match": "example.com/unrelated", "packages": []}]),
        )
        .await;
        let (plain, opted_in) = (dir.path().join("plain"), dir.path().join("opted-in"));
        world.vendor(&plain, VendorPatches::Off).await.expect("plain run");
        world.vendor(&opted_in, baked()).await.expect("opted-in run");

        let bytes = |output: &Path| std::fs::read(output.join(MANIFEST_FILE)).expect("manifest");
        assert_eq!(bytes(&opted_in), bytes(&plain));
        assert_eq!(
            std::fs::read_dir(opted_in.join("p")).expect("p").count(),
            2,
            "control: no companion placed"
        );
    }
}
