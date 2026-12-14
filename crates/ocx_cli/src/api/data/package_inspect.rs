// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::collections::BTreeMap;

use ocx_console::{Annotation, DataInterface, Theme, TreeItem, human_bytes};
use ocx_package::metadata::{Binaries, Metadata, env::modifier::ModifierKind, visibility::Visibility};
use ocx_package::report::{
    BinaryAttribution, Body, CandidateOut, ClosureDepOut, ClosureOut, EnvVarAttribution, InspectReport, Layer,
    NamespaceAttribution, PackageInspect, Resolution, SurfaceOut, SurfacesOut,
};

use crate::api::Printable;

/// Semantic role of a tree annotation; the [`Theme`] inks each role from one palette entry at render time.
#[derive(Clone)]
enum SemanticAnnotation {
    /// A content digest, or a whole digest-bearing identifier inked as one span so it reads as a single aside.
    Digest(String),
    /// An env-entry visibility tag, in the same palette entry as everywhere else.
    Visibility(Visibility),
    /// A short note next to a value: modifier kind, media type, byte size or dispatch-command divergence.
    Note(String),
    /// Carried verbatim with the renderer's default annotation style.
    Plain(String),
}

impl SemanticAnnotation {
    fn ink(&self, theme: &Theme) -> Annotation {
        match self {
            SemanticAnnotation::Digest(text) => Annotation::new(theme.digest(text)),
            SemanticAnnotation::Visibility(visibility) => Annotation::new(
                theme.visibility(crate::api::data::visibility_style(*visibility), visibility.to_string()),
            ),
            SemanticAnnotation::Note(text) => Annotation::new(theme.note(text)),
            SemanticAnnotation::Plain(text) => Annotation::new(text.clone()),
        }
    }
}

/// The whole plain-format tree for this entry.
fn inspect_tree(inspect: &PackageInspect) -> Node {
    let sections = match &inspect.body {
        Body::Locked { candidates } => vec![candidates_node(candidates)],
        Body::Candidates {
            candidates,
            annotations,
            ..
        } => {
            let mut sections = vec![candidates_node(candidates)];
            sections.extend(annotations_node(annotations));
            sections
        }
        Body::Manifest {
            metadata,
            layers,
            annotations,
            closure,
            ..
        } => {
            let mut sections = vec![metadata_node(metadata), layers_node(layers)];
            sections.extend(annotations_node(annotations));
            if let Some(closure) = closure {
                sections.push(closure_node(closure));
            }
            sections
        }
        Body::Resolved {
            platform,
            metadata,
            layers,
            annotations,
            resolution,
            closure,
            ..
        } => {
            let mut sections = vec![metadata_node(metadata), layers_node(layers)];
            sections.extend(annotations_node(annotations));
            sections.push(resolution_node(resolution, platform));
            if let Some(closure) = closure {
                sections.push(closure_node(closure));
            }
            sections
        }
    };
    Node::identifier_branch(inspect.root_identifier().clone(), sections)
}

/// A plain-text tree node; the JSON path uses the `Serialize` impls.
struct Node {
    label: String,
    /// When set, the label is this identifier inked at render time; takes precedence over `label`.
    identifier: Option<ocx_oci::PackageRef>,
    annotations: Vec<SemanticAnnotation>,
    children: Vec<Node>,
}

impl Node {
    fn leaf(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            identifier: None,
            annotations: Vec::new(),
            children: Vec::new(),
        }
    }

    fn branch(label: impl Into<String>, children: Vec<Node>) -> Self {
        Self {
            label: label.into(),
            identifier: None,
            annotations: Vec::new(),
            children,
        }
    }

    /// A branch whose label is an identifier inked at render time.
    fn identifier_branch(identifier: ocx_oci::PackageRef, children: Vec<Node>) -> Self {
        Self {
            label: String::new(),
            identifier: Some(identifier),
            annotations: Vec::new(),
            children,
        }
    }

    fn with_digest(mut self, text: impl Into<String>) -> Self {
        self.annotations.push(SemanticAnnotation::Digest(text.into()));
        self
    }

    fn with_visibility(mut self, visibility: Visibility) -> Self {
        self.annotations.push(SemanticAnnotation::Visibility(visibility));
        self
    }

    fn with_note(mut self, text: impl Into<String>) -> Self {
        self.annotations.push(SemanticAnnotation::Note(text.into()));
        self
    }

    fn with_plain(mut self, text: impl Into<String>) -> Self {
        self.annotations.push(SemanticAnnotation::Plain(text.into()));
        self
    }
}

impl TreeItem for Node {
    fn label(&self, theme: &Theme) -> String {
        match &self.identifier {
            Some(identifier) => crate::api::data::ink_identifier(theme, identifier),
            None => self.label.clone(),
        }
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn annotations(&self, theme: &Theme) -> Vec<Annotation> {
        self.annotations.iter().map(|a| a.ink(theme)).collect()
    }
}

fn metadata_node(metadata: &Metadata) -> Node {
    let mut children = vec![Node::leaf(format!("version {}", metadata.version() as u8))];
    if let Some(strip) = metadata.strip_components() {
        children.push(Node::leaf(format!("strip_components {strip}")));
    }

    if let Some(env) = metadata.env()
        && !env.is_empty()
    {
        let vars = env
            .into_iter()
            .map(|var| {
                // A tree render is not a gate: an unknown modifier still gets a row, since `ValidMetadata`
                // already refused bad input on every ingress path.
                let note = match ModifierKind::try_from(&var.modifier) {
                    Ok(kind) => kind.to_string(),
                    Err(_) => "unknown type".to_string(),
                };
                let mut node = Node::leaf(var.key.clone())
                    .with_note(note)
                    .with_visibility(var.visibility);
                if let Some(value) = var.value() {
                    node = node.with_plain(value.to_string());
                }
                node
            })
            .collect();
        children.push(Node::branch("env", vars));
    }

    let deps = metadata.dependencies();
    if !deps.is_empty() {
        let dep_nodes = deps
            .iter()
            .map(|dep| Node::leaf(dep.name().to_string()).with_digest(dep.identifier.to_string()))
            .collect();
        children.push(Node::branch("dependencies", dep_nodes));
    }

    if let Some(entrypoints) = metadata.entrypoints()
        && !entrypoints.is_empty()
    {
        let names = entrypoints
            .iter()
            .map(|(name, entry)| {
                let node = Node::leaf(name.to_string());
                // Only when it diverges from the invocable name.
                match entry.command() {
                    Some(cmd) if cmd.as_str() != name.as_str() => node.with_note(format!("-> {cmd}")),
                    _ => node,
                }
            })
            .collect();
        children.push(Node::branch("entrypoints", names));
    }

    // `None` = undeclared (no node); `Some(empty)` = declared zero executables, rendered explicitly.
    if let Some(binaries) = metadata.binaries() {
        children.push(binaries_node(binaries));
    }

    Node::branch("metadata", children)
}

fn binaries_node(binaries: &Binaries) -> Node {
    if binaries.is_empty() {
        return Node::leaf("binaries (none declared)");
    }
    let names = binaries.iter().map(|name| Node::leaf(name.to_string())).collect();
    Node::branch("binaries", names)
}

fn candidates_node(candidates: &[CandidateOut]) -> Node {
    // No media type: every image-index child is a manifest, and the constant pushes size off a
    // narrow terminal. A lock projection has no size.
    let entries = candidates
        .iter()
        .map(|c| {
            let node = Node::leaf(c.platform.to_string()).with_digest(c.digest.to_string());
            match c.size {
                Some(size) => node.with_note(human_bytes(size.get())),
                None => node,
            }
        })
        .collect();
    Node::branch("candidates", entries)
}

/// The discriminating tail of a media type (`…image.layer.v1.tar+gzip` → `tar+gzip`).
fn media_type_suffix(media_type: &str) -> &str {
    media_type.rsplit('.').next().unwrap_or(media_type)
}

/// Renders the manifest's layers as a `layers` branch, one indexed leaf per layer.
fn layers_node(layers: &[Layer]) -> Node {
    let entries = layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let node = Node::leaf(format!("[{i}]"))
                .with_digest(layer.digest.to_string())
                .with_note(media_type_suffix(&layer.media_type).to_string());
            match layer.size {
                Some(size) => node.with_note(human_bytes(size.get())),
                None => node,
            }
        })
        .collect();
    Node::branch("layers", entries)
}

/// Renders the `annotations` branch; `None` when empty. Both strings are registry-supplied, so escaped.
fn annotations_node(annotations: &BTreeMap<String, String>) -> Option<Node> {
    if annotations.is_empty() {
        return None;
    }
    let entries = annotations
        .iter()
        .map(|(key, value)| {
            Node::leaf(super::sanitize_for_terminal(key)).with_plain(super::sanitize_for_terminal(value))
        })
        .collect();
    Some(Node::branch("annotations", entries))
}

/// Renders the `resolution` branch: the selected platform, then the OCI walk. The platform shows
/// here because a libc refinement is visible nowhere else in the tree.
fn resolution_node(resolution: &Resolution, platform: &ocx_oci::Platform) -> Node {
    // No `pinned` leaf: it is the tree root, byte for byte.
    let chain = resolution
        .chain
        .iter()
        .map(|c| {
            let node = Node::leaf(c.role.clone()).with_digest(c.digest.to_string());
            match c.size {
                Some(size) => node.with_note(human_bytes(size.get())),
                None => node,
            }
        })
        .collect();
    Node::branch(
        "resolution",
        vec![Node::leaf(format!("platform {platform}")), Node::branch("chain", chain)],
    )
}

/// Renders the `closure` as a `(*)`-deduped tree rooted at the inspected package. Dedup keys on
/// content digest, not the tag-bearing identifier, so a diamond's shared node renders once.
fn closure_node(closure: &ClosureOut) -> Node {
    let mut children = Vec::new();

    // Flat list in transitive-closure order; the DAG edges live in the JSON `deps[].dependencies`.
    if !closure.deps.is_empty() {
        let deps = closure.deps.iter().map(closure_dep_leaf).collect();
        children.push(Node::branch("deps", deps));
    }

    children.push(surfaces_node(&closure.surface));

    for conflict in &closure.conflicts.entrypoints {
        let packages = conflict
            .packages
            .iter()
            .map(|p| Node::leaf(without_digest(p)))
            .collect();
        children.push(Node::branch(
            format!("entrypoint '{}' claimed by multiple packages", conflict.name),
            packages,
        ));
    }
    for conflict in &closure.conflicts.repositories {
        let digests = conflict
            .digests
            .iter()
            .map(|digest| Node::leaf(digest.to_short_string()))
            .collect();
        children.push(Node::branch(
            format!("repository '{}' resolves to multiple digests", conflict.repository),
            digests,
        ));
    }

    Node::branch("closure", children)
}

/// One dependency as a flat leaf: short name, digest-inked identifier and composed visibility.
fn closure_dep_leaf(dep: &ClosureDepOut) -> Node {
    let mut leaf = Node::leaf(dep.name.clone()).with_digest(dep.pinned_identifier.to_string());
    if let Some(visibility) = dep.effective_visibility {
        leaf = leaf.with_visibility(visibility);
    }
    leaf
}

/// A wire identifier without its digest, or verbatim when it does not parse.
fn without_digest(identifier: &str) -> String {
    ocx_oci::PackageRef::parse(identifier)
        .map_or_else(|_| identifier.to_string(), |parsed| parsed.without_digest().to_string())
}

/// The repository's final path segment, as [`ClosureDepOut::name`] carries it, so `deps` reads as
/// the legend for every attribution; verbatim when it does not parse.
fn attribution_name(identifier: &str) -> String {
    ocx_oci::PackageRef::parse(identifier).map_or_else(|_| identifier.to_string(), |parsed| parsed.name().to_string())
}

/// Renders the `interface` and `private` surfaces under one `surface` branch.
fn surfaces_node(surfaces: &SurfacesOut) -> Node {
    Node::branch(
        "surface",
        vec![
            surface_node("interface", &surfaces.interface),
            surface_node("private", &surfaces.private),
        ],
    )
}

/// Renders one [`SurfaceOut`], with a note when `binaries_complete == false`.
fn surface_node(label: &str, surface: &SurfaceOut) -> Node {
    let mut children = Vec::new();
    if !surface.binaries.is_empty() {
        let leaves = surface.binaries.iter().map(binary_attribution_leaf).collect();
        children.push(Node::branch("binaries", leaves));
    }
    if !surface.entrypoints.is_empty() {
        let leaves = surface.entrypoints.iter().map(binary_attribution_leaf).collect();
        children.push(Node::branch("entrypoints", leaves));
    }
    if !surface.env.is_empty() {
        let leaves = surface.env.iter().map(env_var_attribution_leaf).collect();
        children.push(Node::branch("env", leaves));
    }
    if !surface.integrations.is_empty() {
        let leaves = surface.integrations.iter().map(namespace_attribution_leaf).collect();
        children.push(Node::branch("integrations", leaves));
    }
    if !surface.binaries_complete {
        // The trigger is an undeclared claim, never `binaries: []`, which asserts zero and keeps the
        // aggregate complete (`adr_declared_binaries_metadata.md` §1).
        children.push(Node::leaf(
            "binaries incomplete: at least one admitted package leaves binaries undeclared",
        ));
    }
    Node::branch(label.to_string(), children)
}

/// One [`BinaryAttribution`] leaf, attributed by short name so a pinned identifier is not repeated per binary.
fn binary_attribution_leaf(attribution: &BinaryAttribution) -> Node {
    attribution_leaf(&attribution.name, attribution.package.as_deref())
}

/// One [`NamespaceAttribution`] leaf; never the payload, which the closure envelope does not carry.
fn namespace_attribution_leaf(attribution: &NamespaceAttribution) -> Node {
    attribution_leaf(&attribution.namespace, attribution.package.as_deref())
}

/// A claimed name, noted with the owning package's short name when known.
fn attribution_leaf(name: &str, package: Option<&str>) -> Node {
    let leaf = Node::leaf(name);
    match package {
        Some(package) => leaf.with_note(attribution_name(package)),
        None => leaf,
    }
}

/// One [`EnvVarAttribution`] leaf: env key, modifier kind and owning package.
fn env_var_attribution_leaf(attribution: &EnvVarAttribution) -> Node {
    let leaf = Node::leaf(attribution.key.clone()).with_note(attribution.kind.to_string());
    match &attribution.package {
        Some(package) => leaf.with_note(attribution_name(package)),
        None => leaf,
    }
}

impl Printable for InspectReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "InspectReport";

    fn print_plain(&self, data: &DataInterface) {
        for inspect in &self.packages {
            data.print_tree(&inspect_tree(inspect));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ocx_oci::PinnedPackageRef;
    use ocx_package::metadata::dependency::DependencyName;
    use ocx_package::metadata::{
        BinaryName, Entrypoints, ValidMetadata,
        bundle::{Bundle, Version},
        dependency::Dependencies,
        env::Env,
    };
    use ocx_package::report::{ConflictsOut, EntrypointConflictOut, RepositoryConflictOut};
    use ocx_package_manager::report::{
        binary_attributions, env_var_attributions, layers_from_descriptors, namespace_attributions, package_inspect,
        package_inspect_locked,
    };
    use ocx_package_manager::{
        ClosureConflicts, ClosureEdge, ClosureEnvVar, ClosureNode, InspectClosure, InspectResult, Surface,
    };

    use super::*;

    fn bundle_metadata(binaries: Option<Binaries>) -> Metadata {
        Metadata::Bundle(Bundle {
            binaries,
            version: Version::V1,
            strip_components: None,
            env: Env::default(),
            dependencies: Dependencies::default(),
            entrypoints: Entrypoints::default(),
            integrations: Default::default(),
        })
    }

    #[test]
    fn metadata_node_omits_binaries_when_undeclared() {
        let metadata = bundle_metadata(None);
        let node = metadata_node(&metadata);
        assert!(
            !node
                .children
                .iter()
                .any(|child| child.label == "binaries" || child.label == "binaries (none declared)"),
            "undeclared binaries must not render a node"
        );
    }

    #[test]
    fn metadata_node_renders_declared_empty_binaries_as_leaf() {
        let binaries = Binaries::try_from(BTreeSet::new()).expect("empty set is valid");
        let metadata = bundle_metadata(Some(binaries));
        let node = metadata_node(&metadata);
        let leaf = node
            .children
            .iter()
            .find(|child| child.label == "binaries (none declared)")
            .expect("declared-empty binaries renders as a single leaf");
        assert!(leaf.children.is_empty());
    }

    #[test]
    fn metadata_node_lists_declared_binary_names() {
        let names: BTreeSet<BinaryName> = ["ctest", "cmake"]
            .into_iter()
            .map(|name| BinaryName::try_from(name).expect("valid binary name"))
            .collect();
        let binaries = Binaries::try_from(names).expect("no case-fold collisions");
        let metadata = bundle_metadata(Some(binaries));
        let node = metadata_node(&metadata);
        let branch = node
            .children
            .iter()
            .find(|child| child.label == "binaries")
            .expect("declared binaries renders as a branch");
        let labels: Vec<_> = branch.children.iter().map(|child| child.label.clone()).collect();
        assert_eq!(labels, vec!["cmake", "ctest"], "names render in sorted order");
    }

    // ── `--closure` projection: closure { deps, surface, conflicts } ─────────
    //
    // The wire projection (`ocx_package_manager::report::closure_out`) and the plain-render helpers
    // (`closure_node`, `surface_node`) map a hand-built lib-level
    // [`InspectClosure`] into the nested `closure` object and its flat tree.
    // The interface-vs-private axis FILTERING is a lib concern (tested in
    // `ocx_package_manager::tasks::inspect`); these tests pin the WIRE shape and
    // the plain render.

    fn test_identifier() -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::new_registry("toolchain", "example.com").clone_with_tag("1.0")
    }

    fn test_platform() -> ocx_oci::Platform {
        ocx_oci::Platform::any()
    }

    fn pinned(repo: &str, hex_char: char) -> ocx_oci::PinnedPackageRef {
        let id = ocx_oci::PackageRef::new_registry(repo, "example.com")
            .clone_with_digest(ocx_oci::Digest::Sha256(hex_char.to_string().repeat(64)));
        ocx_oci::PinnedPackageRef::try_from(id).expect("digest-bearing identifier is always pinnable")
    }

    fn fake_digest(hex_char: char) -> String {
        format!("sha256:{}", hex_char.to_string().repeat(64))
    }

    fn binaries_of(names: &[&str]) -> Binaries {
        let set: BTreeSet<BinaryName> = names
            .iter()
            .map(|name| BinaryName::try_from(*name).expect("valid binary name"))
            .collect();
        Binaries::try_from(set).expect("fixture names never case-fold collide")
    }

    fn env_var(key: &str, kind: ModifierKind, visibility: Visibility) -> ClosureEnvVar {
        ClosureEnvVar {
            key: key.to_string(),
            kind,
            separator: None,
            value: Some(format!("{key}-value")),
            visibility,
        }
    }

    /// A `list`-kind fixture carrying an explicit separator — the sibling of
    /// [`env_var`] for the one kind that has one.
    fn env_list_var(key: &str, separator: &str, visibility: Visibility) -> ClosureEnvVar {
        ClosureEnvVar {
            key: key.to_string(),
            kind: ModifierKind::List,
            separator: Some(separator.to_string()),
            value: Some(format!("{key}-value")),
            visibility,
        }
    }

    /// Builds a minimal `Manifest`-mode `InspectResult` carrying `closure`
    /// (or `None`, the no-`--closure` case).
    fn manifest_result(root: ocx_oci::PinnedPackageRef, closure: Option<InspectClosure>) -> InspectResult {
        manifest_result_with_annotations(root, closure, BTreeMap::new())
    }

    fn manifest_result_with_annotations(
        root: ocx_oci::PinnedPackageRef,
        closure: Option<InspectClosure>,
        annotations: BTreeMap<String, String>,
    ) -> InspectResult {
        InspectResult::Manifest {
            pinned: root,
            metadata: ValidMetadata::try_from(bundle_metadata(None)).expect("bare bundle metadata is always valid"),
            layers: vec![],
            annotations,
            closure,
        }
    }

    /// A non-root closure node with the given composed-from-root visibility.
    fn dep_node(identifier: ocx_oci::PinnedPackageRef, effective_visibility: Visibility) -> ClosureNode {
        ClosureNode {
            identifier,
            config_digest: ocx_oci::Digest::Sha256("e".repeat(64)),
            effective_visibility: Some(effective_visibility),
            binaries: None,
            entrypoints: vec![],
            env: vec![],
            integrations: vec![],
            dependencies: vec![],
            is_root: false,
        }
    }

    /// The root closure node — no composed-from-root visibility.
    fn root_node(identifier: ocx_oci::PinnedPackageRef) -> ClosureNode {
        ClosureNode {
            identifier,
            config_digest: ocx_oci::Digest::Sha256("e".repeat(64)),
            effective_visibility: None,
            binaries: None,
            entrypoints: vec![],
            env: vec![],
            integrations: vec![],
            dependencies: vec![],
            is_root: true,
        }
    }

    /// A lib-level [`Surface`] with only env entries (binaries/entrypoints
    /// empty), the common shape the wire tests need.
    fn surface_with_env(env: Vec<(ocx_oci::PinnedPackageRef, ClosureEnvVar)>, binaries_complete: bool) -> Surface {
        Surface {
            binaries: vec![],
            entrypoints: vec![],
            env,
            integrations: vec![],
            binaries_complete,
        }
    }

    fn empty_surface(binaries_complete: bool) -> Surface {
        surface_with_env(vec![], binaries_complete)
    }

    fn closure_of(nodes: Vec<ClosureNode>, interface: Surface, private: Surface) -> InspectClosure {
        InspectClosure {
            nodes,
            interface,
            private,
            conflicts: ClosureConflicts::default(),
        }
    }

    /// An empty wire [`SurfaceOut`] for the render tests.
    fn empty_surface_out(binaries_complete: bool) -> SurfaceOut {
        SurfaceOut {
            binaries: vec![],
            entrypoints: vec![],
            env: vec![],
            integrations: vec![],
            binaries_complete,
        }
    }

    // ── Lock projection (`ocx inspect` default mode) ──────────────────────

    /// The lock's platform-to-leaf map becomes the `candidates` array, one
    /// entry per platform, each naming the pullable reference so a consumer
    /// never splices `identifier` and `digest` by hand.
    #[test]
    fn json_locked_projects_every_platform_as_a_candidate() {
        let platforms = std::collections::BTreeMap::from([
            ("linux/amd64".to_string(), ocx_oci::Digest::Sha256("a".repeat(64))),
            ("darwin/arm64".to_string(), ocx_oci::Digest::Sha256("b".repeat(64))),
        ]);
        let report =
            package_inspect_locked("toolchain".into(), test_identifier(), &platforms).expect("canonical platform keys");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");

        assert_eq!(value["name"], "toolchain", "the entry names itself by binding");
        assert_eq!(value["identifier"], "example.com/toolchain:1.0");
        let candidates = value["candidates"].as_array().expect("candidates is an array");
        assert_eq!(
            candidates.iter().map(|c| c["platform"].clone()).collect::<Vec<_>>(),
            [
                serde_json::json!({"os": "darwin", "architecture": "arm64"}),
                serde_json::json!({"os": "linux", "architecture": "amd64"}),
            ],
            "candidates follow the lock's canonical platform-key order: {candidates:?}"
        );
        assert_eq!(
            candidates[1]["pinned_identifier"],
            format!("example.com/toolchain:1.0@sha256:{}", "a".repeat(64)),
            "each candidate is a pullable reference"
        );
    }

    /// Nothing was selected, so nothing is pinned at the entry level and no
    /// descriptor was read: `pinned_identifier`, `digest`, `media_type`
    /// and `size` are all absent rather than faked.
    ///
    /// Absence is the signal — the same convention `ClosureDepOut.binaries`
    /// uses. A zero size or an empty pinned string would read as a measured
    /// value.
    #[test]
    fn json_locked_omits_what_the_lock_does_not_record() {
        let platforms =
            std::collections::BTreeMap::from([("linux/amd64".to_string(), ocx_oci::Digest::Sha256("a".repeat(64)))]);
        let report =
            package_inspect_locked("toolchain".into(), test_identifier(), &platforms).expect("canonical platform keys");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        let object = value.as_object().expect("top-level JSON is an object");

        assert!(
            !object.contains_key("pinned_identifier") && !object.contains_key("digest"),
            "a lock projection selects no artifact, so it pins none: {value}"
        );
        let candidate = value["candidates"][0].as_object().expect("candidate is an object");
        assert!(
            !candidate.contains_key("media_type") && !candidate.contains_key("size"),
            "the lock records leaf digests, not descriptors: {value}"
        );
    }

    /// A lock projection roots its plain tree at the DECLARED identifier —
    /// tag and all. The lock stores the bare repository, so rooting anywhere
    /// lock-derived drops the `:tag` every other inspect view shows.
    ///
    /// Asserts on `tree()`, the node `print_plain` actually renders, not on a
    /// hand-assembled equivalent.
    #[test]
    fn locked_plain_tree_roots_at_the_declared_identifier() {
        let platforms =
            std::collections::BTreeMap::from([("linux/amd64".to_string(), ocx_oci::Digest::Sha256("a".repeat(64)))]);
        let report =
            package_inspect_locked("toolchain".into(), test_identifier(), &platforms).expect("canonical platform keys");

        let root = inspect_tree(&report);
        assert_eq!(
            root.identifier.as_ref().map(ToString::to_string),
            Some("example.com/toolchain:1.0".to_string()),
            "the root keeps the declared tag"
        );
        let mut text = Vec::new();
        collect_node_text(&root, &mut text);
        assert!(
            text.iter().any(|entry| entry == "candidates"),
            "the only section is the candidate listing: {text:?}"
        );
        assert!(
            !text.iter().any(|entry| entry.contains("iB") || entry.ends_with(" B")),
            "no size annotation without a descriptor to read one from: {text:?}"
        );
    }

    /// The `--resolve` sibling: where something WAS pinned, the tree roots at
    /// the pinned identifier, so this test and the one above pin both sides of
    /// `root_identifier`'s branch.
    #[test]
    fn resolved_plain_tree_roots_at_the_pinned_identifier() {
        let root = pinned("toolchain", 'a');
        let report = package_inspect(
            "toolchain".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, None),
        )
        .expect("well-formed layer digests");
        assert_eq!(
            inspect_tree(&report).identifier.as_ref().map(ToString::to_string),
            Some(format!("example.com/toolchain@sha256:{}", "a".repeat(64))),
        );
    }

    // ── JSON projection ───────────────────────────────────────────────────

    /// Every row that names a package carries `identifier`, and a pinned row adds
    /// `pinned_identifier` and `digest` with it: the entry, each closure node and each candidate.
    /// The old keys (`pinned_digest`, `pinned`, a digest-bearing closure `identifier`) are gone.
    #[test]
    fn json_pinned_entry_carries_identifier_pinned_identifier_and_digest() {
        let root = pinned("toolchain", 'a');
        let dep = pinned("dep", 'b');
        let mut dep_node = dep_node(dep.clone(), Visibility::PUBLIC);
        dep_node.dependencies = vec![ClosureEdge {
            identifier: pinned("leaf", 'c'),
            visibility: Visibility::PUBLIC,
            name: DependencyName::try_from("leaf").expect("valid dependency name"),
        }];
        let closure = closure_of(
            vec![dep_node, root_node(root.clone())],
            empty_surface(true),
            empty_surface(true),
        );
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root.clone(), Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");

        assert_eq!(value["identifier"], "example.com/toolchain:1.0");
        // The pin is the identifier as named plus the digest, whatever tag the resolved reference carried.
        assert_eq!(
            value["pinned_identifier"],
            format!("example.com/toolchain:1.0@{}", root.digest())
        );
        assert_eq!(value["digest"], root.digest().to_string());
        assert!(value.get("pinned_digest").is_none(), "old key survived: {value}");

        let node = &value["closure"]["deps"][0];
        assert_eq!(node["identifier"], "example.com/dep");
        assert_eq!(node["pinned_identifier"], dep.to_string());
        assert_eq!(node["digest"], dep.digest().to_string());
        let edge = &node["dependencies"][0];
        assert_eq!(edge["pinned_identifier"], pinned("leaf", 'c').to_string());
        assert!(edge.get("identifier").is_none(), "an edge names its pin only: {edge}");

        let platforms =
            std::collections::BTreeMap::from([("linux/amd64".to_string(), ocx_oci::Digest::Sha256("a".repeat(64)))]);
        let locked = package_inspect_locked("toolchain".into(), test_identifier(), &platforms).expect("canonical");
        let locked = serde_json::to_value(&locked).expect("PackageInspect always serializes");
        let candidate = locked["candidates"][0].as_object().expect("candidate is an object");
        assert_eq!(
            candidate["pinned_identifier"],
            format!("example.com/toolchain:1.0@sha256:{}", "a".repeat(64))
        );
        assert_eq!(candidate["digest"], format!("sha256:{}", "a".repeat(64)));
        assert!(!candidate.contains_key("pinned"), "old key survived: {candidate:?}");
    }

    /// Backward-compat pin ("existing inspect bodies byte-unchanged without
    /// `--closure`"): with no closure requested, the top-level JSON object
    /// must not carry a `closure` key at all.
    #[test]
    fn json_closure_key_absent_without_closure_flag() {
        let root = pinned("toolchain", 'a');
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, None),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        assert!(
            !value
                .as_object()
                .expect("top-level JSON is an object")
                .contains_key("closure"),
            "no --closure requested, closure key must be absent: {value}"
        );
    }

    fn annotated_report(pairs: &[(&str, &str)]) -> PackageInspect {
        let annotations = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result_with_annotations(pinned("toolchain", 'a'), None, annotations),
        )
        .expect("well-formed layer digests")
    }

    #[test]
    fn json_carries_annotations_sorted() {
        let report = annotated_report(&[("org.example.b", "2"), ("org.example.a", "1")]);
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        assert_eq!(
            value["annotations"],
            serde_json::json!({"org.example.a": "1", "org.example.b": "2"})
        );
    }

    #[test]
    fn json_annotations_absent_when_empty_or_locked() {
        let value = serde_json::to_value(annotated_report(&[])).expect("serializes");
        assert!(value.get("annotations").is_none(), "empty map must be omitted: {value}");

        let platforms =
            std::collections::BTreeMap::from([("linux/amd64".to_string(), ocx_oci::Digest::Sha256("a".repeat(64)))]);
        let locked = package_inspect_locked("toolchain".into(), test_identifier(), &platforms).expect("canonical");
        let value = serde_json::to_value(&locked).expect("serializes");
        assert!(
            value.get("annotations").is_none(),
            "a lock projection has none: {value}"
        );
    }

    #[test]
    fn tree_annotations_branch_sorted_with_plain_values() {
        let root = inspect_tree(&annotated_report(&[("org.example.b", "2"), ("org.example.a", "1")]));
        let branch = root
            .children
            .iter()
            .find(|c| c.label == "annotations")
            .expect("annotations branch");
        let labels: Vec<_> = branch.children.iter().map(|c| c.label.clone()).collect();
        assert_eq!(labels, vec!["org.example.a", "org.example.b"]);
        assert!(matches!(&branch.children[0].annotations[..], [SemanticAnnotation::Plain(v)] if v == "1"));
        assert!(
            !inspect_tree(&annotated_report(&[]))
                .children
                .iter()
                .any(|c| c.label == "annotations"),
            "no branch when empty"
        );
    }

    #[test]
    fn tree_annotation_value_escapes_terminal_sequences() {
        let root = inspect_tree(&annotated_report(&[("k", "\u{1b}[31mred")]));
        let mut text = Vec::new();
        collect_node_text(&root, &mut text);
        assert!(!text.iter().any(|t| t.contains('\u{1b}')), "raw ESC leaked: {text:?}");
    }

    /// `closure.deps` lists the transitive dependencies (never the root) in
    /// transitive-closure order, each carrying its composed-from-root
    /// `effective_visibility`.
    #[test]
    fn json_closure_deps_exclude_root_and_carry_effective_visibility() {
        let root = pinned("root", 'a');
        let dep = pinned("dep", 'b');
        let closure = closure_of(
            vec![dep_node(dep, Visibility::PUBLIC), root_node(root.clone())],
            empty_surface(true),
            empty_surface(true),
        );
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");

        let deps = value["closure"]["deps"].as_array().expect("closure.deps is an array");
        assert_eq!(deps.len(), 1, "the root is excluded from deps: {deps:?}");
        assert!(
            deps.iter()
                .all(|d| !d["identifier"].as_str().unwrap_or_default().contains("root")),
            "root must never appear in deps: {deps:?}"
        );
        let dep_entry = &deps[0];
        assert!(dep_entry["identifier"].as_str().unwrap_or_default().contains("dep"));
        assert_eq!(dep_entry["effective_visibility"], "public");
    }

    /// Tri-state `binaries` wire contract per dep: key absent for undeclared,
    /// `[]` for an explicit empty claim, `[names...]` for a declared claim.
    #[test]
    fn json_closure_dep_binaries_tri_state() {
        let root = pinned("root", 'a');
        // Marker names must not be substrings of one another — `find` matches
        // by `contains`, and "no-claim-dep".contains("claim-dep") is true.
        let undeclared = pinned("no-claim-dep", 'b');
        let empty = pinned("zero-claim-dep", 'c');
        let declared = pinned("named-claim-dep", 'd');

        let closure = closure_of(
            vec![
                ClosureNode {
                    binaries: None,
                    ..dep_node(undeclared, Visibility::PUBLIC)
                },
                ClosureNode {
                    binaries: Some(binaries_of(&[])),
                    ..dep_node(empty, Visibility::PUBLIC)
                },
                ClosureNode {
                    binaries: Some(binaries_of(&["x"])),
                    ..dep_node(declared, Visibility::PUBLIC)
                },
                root_node(root.clone()),
            ],
            empty_surface(false),
            empty_surface(false),
        );
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        let deps = value["closure"]["deps"].as_array().expect("closure.deps is an array");
        let find = |marker: &str| {
            deps.iter()
                .find(|d| d["identifier"].as_str().unwrap_or_default().contains(marker))
                .unwrap_or_else(|| panic!("no dep matches '{marker}': {deps:?}"))
        };

        assert!(
            !find("no-claim-dep").as_object().unwrap().contains_key("binaries"),
            "undeclared binaries must omit the key entirely"
        );
        assert_eq!(
            find("zero-claim-dep")["binaries"],
            serde_json::json!([]),
            "an explicit empty declaration must serialize as an empty array"
        );
        assert_eq!(find("named-claim-dep")["binaries"], serde_json::json!(["x"]));
    }

    /// C-016: a `deps` entry's `integrations` is a plain array — always
    /// present, `[]` when the dep declares none (unlike `binaries`' tri-state,
    /// there is no `skip_serializing_if` here). Pins that contract so adding
    /// one later reds this test instead of silently dropping the key on a
    /// consumer that always reads it.
    #[test]
    fn json_closure_dep_integrations_present_as_empty_array_when_none_declared() {
        let root = pinned("root", 'a');
        let dep = pinned("dep", 'b');
        let closure = closure_of(
            vec![dep_node(dep, Visibility::PUBLIC), root_node(root.clone())],
            empty_surface(true),
            empty_surface(true),
        );
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        let dep_entry = &value["closure"]["deps"][0];
        assert_eq!(
            dep_entry["integrations"],
            serde_json::json!([]),
            "a dep declaring no integrations must still carry the key as an empty array, \
             never omitted: {dep_entry}"
        );
    }

    /// `closure.surface` carries BOTH the `interface` and `private`
    /// projections (each with the four keys), and `closure.conflicts` is
    /// always present — never omitted, even when empty.
    #[test]
    fn json_closure_surface_carries_interface_private_and_conflicts() {
        let root = pinned("root", 'a');
        let closure = closure_of(vec![root_node(root.clone())], empty_surface(true), empty_surface(true));
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        let closure_val = value["closure"].as_object().expect("closure is an object");

        assert!(closure_val.contains_key("deps"), "closure carries a deps array");
        let surface = closure_val["surface"].as_object().expect("surface object present");
        for axis in ["interface", "private"] {
            let projection = surface
                .get(axis)
                .and_then(serde_json::Value::as_object)
                .unwrap_or_else(|| panic!("surface.{axis} object present: {surface:?}"));
            assert!(projection.get("binaries").is_some_and(serde_json::Value::is_array));
            assert!(projection.get("entrypoints").is_some_and(serde_json::Value::is_array));
            assert!(projection.get("env").is_some_and(serde_json::Value::is_array));
            assert!(
                projection
                    .get("binaries_complete")
                    .is_some_and(serde_json::Value::is_boolean)
            );
        }
        let conflicts = closure_val["conflicts"]
            .as_object()
            .expect("closure.conflicts object present");
        assert!(conflicts.get("entrypoints").is_some_and(serde_json::Value::is_array));
        assert!(conflicts.get("repositories").is_some_and(serde_json::Value::is_array));
    }

    /// A layer descriptor whose digest does not parse fails the projection rather than reporting a bogus layer.
    #[test]
    fn layer_from_descriptors_rejects_unparseable_digest() {
        let descriptor = ocx_oci::Descriptor {
            digest: "nope".to_string(),
            ..Default::default()
        };
        assert!(layers_from_descriptors(&[descriptor]).is_err());
    }

    /// A surface `env` array projects each exposed env key with its modifier
    /// kind under `kind` and the declaring package under `package`.
    #[test]
    fn json_closure_surface_env_carries_key_kind_and_package() {
        let root = pinned("root", 'a');
        let dep = pinned("dep", 'b');
        let interface = surface_with_env(
            vec![
                (root.clone(), env_var("PATH", ModifierKind::Path, Visibility::PUBLIC)),
                (
                    dep.clone(),
                    env_var("DEP_HOME", ModifierKind::Constant, Visibility::PUBLIC),
                ),
            ],
            true,
        );
        let closure = closure_of(
            vec![dep_node(dep, Visibility::PUBLIC), root_node(root.clone())],
            interface,
            empty_surface(true),
        );
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        let env = value["closure"]["surface"]["interface"]["env"]
            .as_array()
            .expect("closure.surface.interface.env is an array");

        let path = env.iter().find(|e| e["key"] == "PATH").expect("PATH env entry present");
        assert_eq!(path["kind"], "path", "modifier kind serializes under `kind`");
        assert!(
            path["package"].as_str().unwrap_or_default().contains("root"),
            "env entry carries its declaring package: {path}"
        );
        let dep_home = env
            .iter()
            .find(|e| e["key"] == "DEP_HOME")
            .expect("DEP_HOME env entry present");
        assert_eq!(dep_home["kind"], "constant");
        assert!(dep_home["package"].as_str().unwrap_or_default().contains("dep"));
    }

    /// A `list`-kind surface entry additionally carries its declared
    /// `separator`; a `path` entry sharing the same array has no such key.
    #[test]
    fn json_closure_surface_env_list_entry_carries_separator() {
        let root = pinned("root", 'a');
        let interface = surface_with_env(
            vec![
                (root.clone(), env_list_var("GODEBUG", ",", Visibility::PUBLIC)),
                (root.clone(), env_var("PATH", ModifierKind::Path, Visibility::PUBLIC)),
            ],
            true,
        );
        let closure = closure_of(vec![root_node(root.clone())], interface, empty_surface(true));
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        let env = value["closure"]["surface"]["interface"]["env"]
            .as_array()
            .expect("closure.surface.interface.env is an array");

        let godebug = env
            .iter()
            .find(|e| e["key"] == "GODEBUG")
            .expect("GODEBUG env entry present");
        assert_eq!(godebug["kind"], "list");
        assert_eq!(godebug["separator"], ",");

        let path = env.iter().find(|e| e["key"] == "PATH").expect("PATH env entry present");
        assert!(
            path.get("separator").is_none(),
            "a path entry must carry no separator key: {path}"
        );
    }

    /// The closure surface spells the attributed key `integration_key` — the
    /// same word the flat `ocx env` / `ocx package env` envelope uses — and
    /// carries no payload.
    ///
    /// The literal key is asserted, not just the pair's presence: a consumer
    /// filters with `select(.integration_key=="...")`, and `jq` answers `null`
    /// for a missing key instead of erroring, so a regression would be silent
    /// on the consumer side.
    #[test]
    fn json_closure_surface_integrations_key_is_integration_key() {
        let root = pinned("root", 'a');
        let interface = Surface {
            integrations: vec![(root.clone(), "com.example.tool".to_string())],
            ..empty_surface(true)
        };
        let closure = closure_of(vec![root_node(root.clone())], interface, empty_surface(true));
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        let integrations = value["closure"]["surface"]["interface"]["integrations"]
            .as_array()
            .expect("closure.surface.interface.integrations is an array");
        let entry = integrations
            .first()
            .and_then(serde_json::Value::as_object)
            .unwrap_or_else(|| panic!("one admitted namespace projects one row: {integrations:?}"));

        assert_eq!(
            entry.get("integration_key").and_then(serde_json::Value::as_str),
            Some("com.example.tool"),
            "the key is spelled `integration_key`, matching the flat env envelope: {entry:?}"
        );
        assert!(
            !entry.contains_key("namespace"),
            "`namespace` is the retired spelling: {entry:?}"
        );
        assert!(
            !entry.contains_key("name"),
            "`name` is the binaries/entrypoints spelling and must not appear here: {entry:?}"
        );
        assert!(
            !entry.contains_key("value"),
            "the closure envelope is payload-free: {entry:?}"
        );
        assert!(
            entry
                .get("package")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .contains("root"),
            "the row attributes to the declaring package: {entry:?}"
        );
    }

    /// The array is always present, `[]` when nothing declares a namespace —
    /// absent and empty are not two states here (unlike `deps[].binaries`).
    #[test]
    fn json_closure_surface_integrations_present_as_empty_array() {
        let root = pinned("root", 'a');
        let closure = closure_of(vec![root_node(root.clone())], empty_surface(true), empty_surface(true));
        let report = package_inspect(
            "test".into(),
            test_identifier(),
            test_platform(),
            manifest_result(root, Some(closure)),
        )
        .expect("well-formed layer digests");
        let value = serde_json::to_value(&report).expect("PackageInspect always serializes");
        for axis in ["interface", "private"] {
            assert_eq!(
                value["closure"]["surface"][axis]["integrations"],
                serde_json::json!([]),
                "surface.{axis}.integrations must be an empty array, never omitted"
            );
        }
    }

    // ── Plain render ──────────────────────────────────────────────────────

    /// Recursively flattens a rendered [`Node`] into its raw label + text
    /// annotations (skipping the `Visibility` variant, which carries no free
    /// text). Reads the private fields directly — this test module is a
    /// descendant of the defining module, same idiom as the `metadata_node`
    /// tests above.
    fn collect_node_text(node: &Node, out: &mut Vec<String>) {
        out.push(node.label.clone());
        for annotation in &node.annotations {
            match annotation {
                SemanticAnnotation::Digest(text) | SemanticAnnotation::Note(text) | SemanticAnnotation::Plain(text) => {
                    out.push(text.clone());
                }
                SemanticAnnotation::Visibility(_) => {}
            }
        }
        for child in &node.children {
            collect_node_text(child, out);
        }
    }

    /// Collect every annotation across a rendered subtree.
    fn collect_annotations<'a>(node: &'a Node, out: &mut Vec<&'a SemanticAnnotation>) {
        out.extend(node.annotations.iter());
        for child in &node.children {
            collect_annotations(child, out);
        }
    }

    /// One wire `deps` entry with the given short name / digest hex / visibility.
    fn dep_out(name: &str, hex: char, visibility: Visibility) -> ClosureDepOut {
        let identifier = ocx_oci::PackageRef::parse(&format!("example.com/{name}:1.0")).expect("valid identifier");
        let digest = ocx_oci::Digest::try_from(fake_digest(hex).as_str()).expect("valid digest");
        ClosureDepOut {
            name: name.to_string(),
            identifier: identifier.clone(),
            pinned_identifier: PinnedPackageRef::pin(&identifier, digest.clone()),
            digest,
            effective_visibility: Some(visibility),
            binaries: None,
            entrypoints: vec![],
            integrations: vec![],
            dependencies: vec![],
        }
    }

    /// The `closure` branch renders a FLAT `deps` list — each dep once, labelled
    /// by short name with the whole identifier digest-inked and its visibility
    /// tagged — plus a `surface` branch. No `(*)` markers, no root repetition,
    /// no nesting of a dep's own dependencies.
    #[test]
    fn closure_node_renders_flat_deps_with_visibility_and_surface_branch() {
        let closure = ClosureOut {
            deps: vec![
                dep_out("deps-mid", 'c', Visibility::INTERFACE),
                dep_out("deps-leaf", 'd', Visibility::PUBLIC),
            ],
            surface: SurfacesOut {
                interface: empty_surface_out(true),
                private: empty_surface_out(true),
            },
            conflicts: ConflictsOut {
                entrypoints: vec![],
                repositories: vec![],
            },
        };

        let node = closure_node(&closure);
        assert_eq!(node.label, "closure");
        let top_labels: Vec<&str> = node.children.iter().map(|child| child.label.as_str()).collect();
        assert!(top_labels.contains(&"deps"), "a deps branch is present: {top_labels:?}");
        assert!(
            top_labels.contains(&"surface"),
            "a surface branch is present: {top_labels:?}"
        );

        let mut text = Vec::new();
        collect_node_text(&node, &mut text);
        let joined = text.join(" | ");
        assert!(joined.contains("deps-mid") && joined.contains("deps-leaf"));
        assert!(
            !joined.contains("(*)"),
            "the flat deps list carries no (*) markers: {joined}"
        );
        assert_eq!(
            text.iter().filter(|t| t.contains(&fake_digest('c'))).count(),
            1,
            "each dep identifier renders exactly once (no re-expansion): {joined}"
        );

        // Each dep leaf carries a whole-identifier digest annotation and a
        // visibility tag.
        let mut annotations = Vec::new();
        collect_annotations(&node, &mut annotations);
        assert!(
            annotations
                .iter()
                .any(|a| matches!(a, SemanticAnnotation::Digest(text) if text.contains("deps-mid"))),
            "a dep's identifier is a whole-identifier digest span"
        );
        assert!(
            annotations
                .iter()
                .any(|a| matches!(a, SemanticAnnotation::Visibility(_))),
            "a dep carries its composed-from-root visibility tag"
        );
    }

    /// Interface-projection conflicts render under the `closure` branch as
    /// their own branches — the colliding entrypoint / repository names the
    /// branch, and each colliding party is one child leaf, shortened
    /// (identifier without digest / short digest). Never one joined cell: a
    /// joined list of pinned identifiers is the widest line the view can
    /// produce, and this fires exactly when the user must decide something.
    #[test]
    fn closure_node_renders_conflicts_as_child_leaves() {
        let closure = ClosureOut {
            deps: vec![],
            surface: SurfacesOut {
                interface: empty_surface_out(true),
                private: empty_surface_out(true),
            },
            conflicts: ConflictsOut {
                entrypoints: vec![EntrypointConflictOut {
                    name: "shared-ep".to_string(),
                    packages: vec![
                        format!("example.com/a@{}", fake_digest('c')),
                        format!("example.com/b@{}", fake_digest('d')),
                    ],
                }],
                repositories: vec![RepositoryConflictOut {
                    repository: "example.com/shared-lib".to_string(),
                    digests: vec![
                        ocx_oci::Digest::try_from(fake_digest('e').as_str()).expect("valid digest"),
                        ocx_oci::Digest::try_from(fake_digest('f').as_str()).expect("valid digest"),
                    ],
                }],
            },
        };

        let node = closure_node(&closure);
        let find = |marker: &str| {
            node.children
                .iter()
                .find(|child| child.label.contains(marker))
                .unwrap_or_else(|| panic!("no conflict branch names '{marker}'"))
        };

        let entrypoint = find("shared-ep");
        let packages: Vec<&str> = entrypoint.children.iter().map(|child| child.label.as_str()).collect();
        assert_eq!(
            packages,
            vec!["example.com/a", "example.com/b"],
            "one leaf per colliding package, digest stripped"
        );
        assert!(
            entrypoint.annotations.is_empty(),
            "the colliding packages are children, never one joined annotation"
        );

        let repository = find("shared-lib");
        let digests: Vec<&str> = repository.children.iter().map(|child| child.label.as_str()).collect();
        assert_eq!(
            digests,
            vec!["sha256:eeeeeeeeeeee", "sha256:ffffffffffff"],
            "one leaf per colliding digest, shortened to 12 hex"
        );
        assert!(
            repository.annotations.is_empty(),
            "the colliding digests are children, never one joined annotation"
        );
    }

    /// A labelled `surface` branch renders declared
    /// binaries/entrypoints/env/integrations as leaves and, when
    /// `binaries_complete == false`, an incompleteness note.
    #[test]
    fn surface_node_renders_binaries_entrypoints_env_and_incomplete_note() {
        let surface = SurfaceOut {
            binaries: binary_attributions(&[(pinned("cmake", 'a'), "cmake".to_string())]),
            entrypoints: binary_attributions(&[(pinned("toolchain", 'b'), "cc".to_string())]),
            env: env_var_attributions(&[(
                pinned("cmake", 'a'),
                env_var("CMAKE_ROOT", ModifierKind::Constant, Visibility::PUBLIC),
            )]),
            integrations: namespace_attributions(&[(pinned("cmake", 'a'), "com.microsoft.vscode".to_string())]),
            binaries_complete: false,
        };

        let node = surface_node("interface", &surface);
        assert_eq!(node.label, "interface");

        let mut text = Vec::new();
        collect_node_text(&node, &mut text);
        let joined = text.join(" | ");

        assert!(
            joined.contains("cmake"),
            "declared binary name renders as a leaf: {joined}"
        );
        assert!(
            joined.contains("cc"),
            "declared entrypoint name renders as a leaf: {joined}"
        );
        assert!(
            joined.contains("CMAKE_ROOT"),
            "an exposed env key renders as a leaf under the env branch: {joined}"
        );
        assert!(
            joined.contains("com.microsoft.vscode"),
            "a declared integration namespace renders as a leaf: {joined}"
        );
        assert!(
            joined.contains("binaries incomplete: at least one admitted package leaves binaries undeclared"),
            "binaries_complete=false renders the undeclared-claim note verbatim — \
             the wording must name the UNDECLARED case, not read as declared-zero: {joined}"
        );
    }

    /// Surface attribution names the owning package by its short name — the
    /// same name the `deps` branch labels it with, so that branch reads as the
    /// legend. The pinned identifier is never re-printed per claim: it would
    /// otherwise repeat once per binary per package (89 columns each).
    #[test]
    fn surface_attribution_names_package_by_short_name() {
        let surface = SurfaceOut {
            binaries: binary_attributions(&[(pinned("toolchain/cmake", 'a'), "cmake".to_string())]),
            entrypoints: vec![],
            env: env_var_attributions(&[(
                pinned("toolchain/cmake", 'a'),
                env_var("CMAKE_ROOT", ModifierKind::Constant, Visibility::PUBLIC),
            )]),
            integrations: vec![],
            binaries_complete: true,
        };
        let node = surface_node("interface", &surface);

        let mut annotations = Vec::new();
        collect_annotations(&node, &mut annotations);
        assert_eq!(
            annotations
                .iter()
                .filter(|a| matches!(a, SemanticAnnotation::Note(text) if text == "cmake"))
                .count(),
            2,
            "the binary leaf and the env leaf each attribute to the package's short name"
        );

        let mut text = Vec::new();
        collect_node_text(&node, &mut text);
        let joined = text.join(" | ");
        assert!(
            !joined.contains(&fake_digest('a')),
            "the pinned identifier must not be re-printed per claim: {joined}"
        );
    }

    /// The completeness note is conditional — a complete surface
    /// (`binaries_complete == true`) must not render an "incomplete" note.
    ///
    /// The zero-binaries + complete shape is exactly what a declared-empty
    /// claim (`binaries: []`) projects to: asserted zero is honest, not a
    /// gap, so no note — distinct from the UNDECLARED case (key absent),
    /// which flips `binaries_complete` and renders the note (tri-state,
    /// `adr_declared_binaries_metadata.md` §1).
    #[test]
    fn surface_node_omits_incomplete_note_when_complete() {
        let node = surface_node("private", &empty_surface_out(true));
        let mut text = Vec::new();
        collect_node_text(&node, &mut text);
        let joined = text.join(" | ");
        assert!(
            !joined.to_lowercase().contains("incomplete"),
            "a complete surface must not render an incomplete note: {joined}"
        );
    }
}
